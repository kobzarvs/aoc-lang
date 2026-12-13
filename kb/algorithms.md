# Алгоритмы и приёмы: когда применять и готовый код

Каталог приёмов, которые встречаются в олимпиадных задачах типа Advent of Code, с проверенными
шаблонами на Rust. Частоты и списки «у автора» посчитаны по репозиторию `happycoder74/adventofcode`
(126 задач, 2015–2025), сводные числа — в [stats.md](stats.md), полный перечень — в [catalog.md](catalog.md).

**Как читать запись.**

- **Сигналы** — слова и свойства условия, по которым приём узнаётся.
- **Рецепт** — как решать.
- **Подводные камни** — где обычно ошибаются (в том числе в коде автора).
- Код вставлен автоматически из `aoc-lang/kb/rust`, где он покрыт тестами (`cargo test` в `aoc-lang/kb/rust`).
  Править нужно там, а не в этом файле.
- **У автора** — задачи репозитория, где приём применён (сначала самые сложные, не более 15).

Быстрый выбор по признакам задачи — в [selector.md](selector.md).

---

## Парсинг и строки

<a id="alg-parse_split"></a>
### Разбиение строки

**Сигналы.** Поля разделены пробелом, запятой, точкой с запятой, стрелкой, двоеточием; «записи вида ключ — значение».

**Рецепт.** Стандартной библиотеки почти всегда достаточно: `split(',')`, `split_whitespace()`,
`split_once(": ")`, `trim()`, `parse::<i64>()`. Две обёртки ниже — чтобы не писать цепочку вручную.

**Подводные камни.** `split(",")` не пропускает пустые поля. Символ `\r` в конце строки ломает `parse()`:
убирайте через `lines()` или `trim()`. Числа со знаком внутри текста надёжнее доставать `nums()` (следующий приём).

<!-- AUTO:code:parse::split_nums -->
```rust
/// Числа через разделитель: `"1,2,3"` → `[1, 2, 3]`.
pub fn split_nums(line: &str, sep: char) -> Vec<i64> {
    line.split(sep)
        .map(|s| s.trim().parse().expect("не число"))
        .collect()
}
```
<!-- /AUTO -->



<!-- AUTO:code:parse::words -->
```rust
/// Слова строки через любые пробелы (срезы исходной строки, без копирования).
pub fn words(line: &str) -> Vec<&str> {
    line.split_whitespace().collect()
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:parse_split -->
- 2025/12 Christmas Tree Farm ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day12/src/part1.rs)) — Нижняя оценка площади (каждый пакет занимает ровно 9 клеток, суммарно 9 * сумма количеств) — необходимое условие, котор…
- 2020/13 Shuttle Search ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_13.c)) — Сравнения по взаимно простым id решаются инкрементально: шаг равен произведению уже согласованных модулей, поэтому обще…
- 2020/16 Ticket Translation ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_16.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_16.c)) — Для каждого поля строится маска допустимых позиций по всем валидным билетам; затем исключение: поле с единственным бито…
- 2022/11 Monkey in the Middle ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_11.py)) — Чтобы числа не росли, worry level берётся по модулю произведения (НОК) всех делителей тестов - результат теста на делим…
- 2022/21 Monkey Math ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_21.py)) — Каждая обезьяна используется один раз, поэтому значение ветки - аффинная функция humn: двух вычислений достаточно для л…
- 2023/12 Hot Springs ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_12.py)) — Свободные точки распределяются по k+1 промежуткам между блоками (m лишних точек); для part 2 нужен memo/DP по (позиция,…
- 2025/07 Laboratories ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day07/src/part2.rs)) — Число путей экспоненциально, но счётчики лучей складываются в узлах — достаточно одной HashMap<столбец -> количество> н…
- 2015/07 Some Assembly Required ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_07.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day07/src/main.rs)) — Явная топологическая сортировка не нужна: очередь с возвратом неразрешённых инструкций в конец сходится не более чем за…
- 2019/02 1202 Program Alarm ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_02.c)) — Пространство входов всего 100x100 — дешевле перебрать, чем анализировать программу; каждую попытку надо запускать на ко…
- 2019/05 Sunny with a Chance of Asteroids ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_05.c)) — Одна VM покрывает обе части — меняется только вход (1 -> 5); VM останавливается на первом ненулевом выводе, поэтому пос…
- 2019/06 Universal Orbit Map ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_06.c)) — Число прямых и непрямых орбит равно сумме глубин всех узлов, то есть сумме размеров поддеревьев; достаточно дерева дете…
- 2020/04 Passport Processing ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_04.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_04.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_04.cpp)) — Пустая строка разделяет паспорта; проверки выносятся в набор мелких функций-валидаторов, а диапазоны фиксированной длин…
- 2020/15 Rambunctious Recitation ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_15.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_15.cpp)) — Массив numbers[value] = последний ход даёт O(1) доступ к предыдущему вхождению; 30 млн ходов — линейная симуляция, а не…
- 2021/04 Giant Squid ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_04.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_04.c)) — Пометку можно хранить прямо в клетке (-1): сумма строки/столбца -5 сигнализирует о бинго, а сумма неотмеченных = сумма…
- 2021/05 Hydrothermal Venture ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_05.c)) — Достаточно счётчика на точку (плотный 2D-массив или hash по Point); диагонали 45° отмечаются синхронным шагом по x и y.
- …и ещё 25 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `parse_split`)
<!-- /AUTO -->



<a id="alg-parse_manual"></a>
### Извлечение чисел и разбор текста

**Сигналы.** «Найти все числа в строке»; смешанный текст вроде `Sensor at x=2, y=18: closest beacon is at x=-2, y=15`;
несколько секций разного формата.

**Рецепт.** `nums()` достаёт все целые числа текста в порядке появления — этим закрывается большая часть
«нерегулярных» форматов. `lines()` и `blocks()` дают строки и абзацы.

**Подводные камни.** Знак минус относится к числу, только если перед ним нет буквы или цифры:
`x=-2` даёт `-2`, а диапазон `2-4` даёт `2` и `4`.

<!-- AUTO:code:parse::nums -->
```rust
/// Все целые числа текста (включая отрицательные) в порядке появления.
pub fn nums(text: &str) -> Vec<i64> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let mut start = i;
            let signed = i > 0 && (b[i - 1] == b'-' || b[i - 1] == b'+');
            if signed && (i < 2 || !b[i - 2].is_ascii_alphanumeric()) {
                start = i - 1;
            }
            let mut j = i;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            out.push(text[start..j].parse().expect("число не влезает в i64"));
            i = j;
        } else {
            i += 1;
        }
    }
    out
}
```
<!-- /AUTO -->



<!-- AUTO:code:parse::lines -->
```rust
/// Строки текста без завершающего перевода строки (пустые строки внутри сохраняются).
pub fn lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .trim_end_matches('\n')
        .lines()
        .map(str::to_string)
        .collect()
}
```
<!-- /AUTO -->



<!-- AUTO:code:parse::blocks -->
```rust
/// Абзацы, разделённые пустой или пробельной строкой (как `text.blocks()` в aoclang): каждый абзац — список строк.
pub fn blocks(text: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut current: Vec<String> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !current.is_empty() {
                out.push(std::mem::take(&mut current));
            }
        } else {
            current.push(line.to_string());
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:parse_manual -->
- 2021/18 Snailfish ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_18.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_18.c)) — Вместо двоичного дерева — плоский список листьев с глубиной: explode/split — локальные операции вставки/удаления над со…
- 2025/10 Factory ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day10/src/part2.rs)) — Кнопки — векторы над целыми числами: для каждой лампы сумма нажатий содержащих её кнопок должна равняться joltage; это…
- 2020/14 Docking Data ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_14.c)) — Маска — 36 бит; в части 2 каждый X удваивает число адресов (2^X адресов), а память адрес -> значение держится в хэш-таб…
- 2021/16 Packet Decoder ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_16.py)) — Битовый поток удобно держать строкой и возвращать остаток из рекурсии; для оператора с 15-битной длиной подпакеты читаю…
- 2023/05 If You Give A Seed A Fertilizer ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_05.py)) — Каждая карта — кусочно-постоянный сдвиг, поэтому интервал достаточно разрезать по границам диапазонов источника и сдвин…
- 2015/05 Doesn't He Have Intern-Elves For This? ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_05.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day05/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_05.cpp)) — Непересекающаяся пара: достаточно помнить индекс первого вхождения каждой пары и сравнивать с index-1; 'xyx' — это прос…
- 2015/06 Probably a Fire Hazard ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_06.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day06/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_06.c)) — Прямоугольник — это срез (numpy) или два вложенных цикла; для 1000 команд на сетке 1000×1000 наивного обновления клеток…
- 2016/08 Two-Factor Authentication ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_08.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_08.c)) — Часть 2 не требует нового кода — достаточно вывести итоговую сетку символами и прочитать буквы.
- 2018/03 No Matter How You Slice It ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day03/src/main.rs) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_03.cpp)) — Одна сетка счётчиков решает обе части: перекрытия — клетки >= 2, искомый прямоугольник — все клетки равны 1.
- 2019/03 Crossed Wires ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2019/aoc_2019_03.cpp)) — Проход по клеткам с запоминанием номера шага первого посещения решает обе части; минимум суммы шагов берётся только по…
- 2020/04 Passport Processing ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_04.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_04.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_04.cpp)) — Пустая строка разделяет паспорта; проверки выносятся в набор мелких функций-валидаторов, а диапазоны фиксированной длин…
- 2020/07 Handy Haversacks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_07.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_07.c)) — Один словарь/хэш 'цвет -> {цвет: количество}' обслуживает обе части: обратный поиск родителей и прямой рекурсивный подс…
- 2020/08 Handheld Halting ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_08.c)) — Пока ip не повторился — исполняем; для части 2 достаточно инвертировать по одному jmp/nop и переигрывать симуляцию.
- 2020/12 Rain Risk ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_12.c)) — Поворот на 90° — это перестановка (dx,dy) -> (-dy,dx); во второй части все команды, кроме F, двигают waypoint, а F двиг…
- 2021/10 Syntax Scoring ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_10.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_10.c)) — Обе части получаются из одного прохода со стеком: ошибка — первая несовпавшая закрывающая, автодополнение — оставшийся…
- …и ещё 6 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `parse_manual`)
<!-- /AUTO -->



<a id="alg-parse_fixed_width"></a>
### Позиционный парсинг

**Сигналы.** Значения стоят в фиксированных колонках, например `[1518-11-01 00:00] Guard #10 begins shift`.

**Рецепт.** Срезы `&line[1..17]`, `&line[19..25]` и так далее; работу со столбцами облегчает `transpose_lines`.

**Подводные камни.** Срезы считаются по байтам: для текста с не-ASCII символами используйте `char_indices()`.

**У автора.**
<!-- AUTO:algos:parse_fixed_width -->
- 2018/04 Repose Record ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day04/src/lib.rs) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_04.cpp)) — Строки приходят перемешанными — сортировка по таймстампу делает события последовательными, дальше линейный FSM-проход;…
- 2023/08 Haunted Wasteland ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_08.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_08.cpp)) — Призраки ходят независимо и периодично, поэтому первый достигнутый 'Z' — период; ответ = НОК периодов, а не одновременн…
- 2025/06 Trash Compactor ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day06/src/part2.rs)) — Разворот строк превращает выровненные вправо числа в выровненные влево: группы операндов разделяются цельнопробельными…
- 2022/05 Supply Stacks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_05.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day05/src/main.rs)) — Колонки читаются с шагом 4 символа (layer[1::4]) снизу вверх; в части 2 блок ящиков переносится без переворота.
<!-- /AUTO -->



<a id="alg-parse_regex"></a>
### Регулярные выражения

**Сигналы.** Строка регулярно устроена, а разбирать вручную долго: `mul(1,2)`, `#1 @ 1,3: 4x4`.

**Рецепт.** Крейт `regex`: один `Regex::new` на все строки, затем `captures(&line)` для одного вхождения
или `find_iter` для всех.

**Подводные камни.** Перекрывающиеся вхождения требуют сдвига начала поиска после каждого совпадения.
Компилировать регулярное выражение внутри цикла по строкам — типичная потеря времени.

**У автора.**
<!-- AUTO:algos:parse_regex -->
- 2015/06 Probably a Fire Hazard ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_06.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day06/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_06.c)) — Прямоугольник — это срез (numpy) или два вложенных цикла; для 1000 команд на сетке 1000×1000 наивного обновления клеток…
- 2015/08 Matchsticks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_08.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day08/src/main.rs)) — Строку не нужно реально декодировать/кодировать — достаточно посчитать разницу длин по правилам: escape-флаг + один про…
- 2015/11 Corporate Policy ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_11.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_11.c)) — Не нужно генерировать всех кандидатов: инкремент одометра с пропуском i/o/l + проверка regex-ами сразу находит следующи…
- 2016/07 Internet Protocol Version 7 ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_07.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_07.c)) — Разделить строку на два «канала» (supernet / hypernet); перекрывающиеся ABA ловятся lookahead (?=(...)) в Python и ручн…
- 2016/08 Two-Factor Authentication ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_08.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_08.c)) — Часть 2 не требует нового кода — достаточно вывести итоговую сетку символами и прочитать буквы.
- 2020/07 Handy Haversacks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_07.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_07.c)) — Один словарь/хэш 'цвет -> {цвет: количество}' обслуживает обе части: обратный поиск родителей и прямой рекурсивный подс…
- 2024/13 Claw Contraption ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_13.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_13.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_13.cpp)) — Решение 2x2 системы по Крамеру в целых числах: a = (d*Cx - b*Cy)/(a*d - b*c), b = (-c*Cx + a*Cy)/(a*d - b*c); при delta…
- 2016/04 Security Through Obscurity ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_04.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day04/src/part1.rs)) — Checksum — это сортировка букв по ключу (-частота, буква); шифр — простой Caesar shift по модулю 26.
- 2020/02 Password Philosophy ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_02.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_02.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_02.cpp)) — Формат 'lo-hi letter: password' разбирается sscanf / stringstream / regex; часть 2 сводится к XOR двух позиционных пров…
- 2023/02 Cube Conundrum ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_02.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2023/aoc_2023_02.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_02.cpp)) — Наборы, разделённые ';', можно не различать: достаточно максимума по каждому цвету на игру, а часть 2 — просто произвед…
- 2024/03 Mull It Over ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2024/src/aoc_2024_03.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_03.c)) — Один regex с альтернативой mul|do|don't сохраняет порядок инструкций; остаётся флаг enabled, который живёт между строка…
<!-- /AUTO -->



<a id="alg-parse_tokens"></a>
### Выражения: разбор методом Пратта

**Сигналы.** Арифметические выражения, вложенные скобки, «неправильные» приоритеты операций, собственный мини-язык.

**Рецепт.** Атом — число, скобка или унарный минус; затем цикл по операторам с приоритетами.
Приоритеты меняются одной таблицей `prec`.

**Подводные камни.** Левоассоциативность требует передавать правой части `min_prec + 1`.
Закрывающая скобка и конец строки — не операторы.

<!-- AUTO:code:parse::eval_math -->
```rust
/// Целочисленное выражение со скобками и приоритетами (`* /` выше `+ -`).
/// Образец разбора методом Пратта: чтобы поменять приоритеты местами, достаточно
/// поменять числа в `prec` — приём для задач с «неправильной» математикой.
pub fn eval_math(src: &str) -> i64 {
    fn skip_spaces(b: &[u8], pos: &mut usize) {
        while *pos < b.len() && b[*pos].is_ascii_whitespace() {
            *pos += 1;
        }
    }
    fn prec(op: u8) -> u8 {
        match op {
            b'*' | b'/' => 2,
            b'+' | b'-' => 1,
            _ => 0,
        }
    }
    fn apply(op: u8, a: i64, b: i64) -> i64 {
        match op {
            b'+' => a + b,
            b'-' => a - b,
            b'*' => a * b,
            _ => a / b,
        }
    }
    fn atom(b: &[u8], pos: &mut usize) -> i64 {
        skip_spaces(b, pos);
        assert!(*pos < b.len(), "eval_math: неожиданный конец выражения");
        match b[*pos] {
            b'(' => {
                *pos += 1;
                let v = expr(b, pos, 0);
                skip_spaces(b, pos);
                assert!(
                    *pos < b.len() && b[*pos] == b')',
                    "eval_math: ожидалась ')'"
                );
                *pos += 1;
                v
            }
            b'-' => {
                *pos += 1;
                -atom(b, pos)
            }
            _ => {
                let start = *pos;
                while *pos < b.len() && b[*pos].is_ascii_digit() {
                    *pos += 1;
                }
                assert!(*pos > start, "eval_math: ожидалось число");
                std::str::from_utf8(&b[start..*pos])
                    .unwrap()
                    .parse()
                    .unwrap()
            }
        }
    }
    /// Выражение, в котором все операторы имеют приоритет не ниже `min_prec`.
    fn expr(b: &[u8], pos: &mut usize, min_prec: u8) -> i64 {
        let mut lhs = atom(b, pos);
        loop {
            skip_spaces(b, pos);
            if *pos >= b.len() {
                break;
            }
            let op = b[*pos];
            let p = prec(op);
            if p == 0 || p < min_prec {
                break; // не оператор (конец, скобка) или приоритет ниже
            }
            *pos += 1;
            // `p + 1` делает операторы левоассоциативными
            lhs = apply(op, lhs, expr(b, pos, p + 1));
        }
        lhs
    }
    let b = src.as_bytes();
    let mut pos = 0;
    let res = expr(b, &mut pos, 0);
    skip_spaces(b, &mut pos);
    assert_eq!(pos, b.len(), "eval_math: лишний ввод в позиции {pos}");
    res
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:parse_tokens -->
- 2022/13 Distress Signal ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_13.py)) — Сравнение удобно делать итеративно со стеком пар (prepend), а для части 2 можно не сортировать, а посчитать число пакет…
<!-- /AUTO -->



<a id="alg-char_arith"></a>
### Символ как число

**Сигналы.** Буквы играют роль чисел: приоритеты `a..z` и `A..Z`, шестнадцатеричные цифры, «сдвиг буквы на N позиций».

**Рецепт.** `c as u8 - b'a'`, `c.to_digit(10)`, `char::from_u32(n)`. Для сеток быстрее всего `line.as_bytes()[x]`.

**Подводные камни.** Вычитание в `u8` переполняется на «не букве»; не-ASCII текст в `u8` не укладывается.

**У автора.**
<!-- AUTO:algos:char_arith -->
- 2015/11 Corporate Policy ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_11.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_11.c)) — Не нужно генерировать всех кандидатов: инкремент одометра с пропуском i/o/l + проверка regex-ами сразу находит следующи…
- 2022/12 Hill Climbing Algorithm ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_12.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_12.c)) — Часть 2 - просто multi-source BFS: положить в очередь все клетки 'a' (альтернатива - обратный BFS от E с обратным огран…
- 2025/03 Lobby ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day03/src/part2.rs)) — Наибольшее число набирается жадно: каждая следующая цифра — максимум в префиксе, из которого ещё можно набрать оставшие…
- 2015/01 Not Quite Lisp ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_01.cpp)) — Часть 2 — та же сумма с ранним выходом на первом отрицательном префиксе; вместо пересчёта срезов достаточно одной перем…
- 2016/04 Security Through Obscurity ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_04.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day04/src/part1.rs)) — Checksum — это сортировка букв по ключу (-частота, буква); шифр — простой Caesar shift по модулю 26.
- 2016/06 Signals and Noise ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_06.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day06/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_06.c)) — zip(*lines) даёт столбцы одной строкой; на столбец достаточно счётчика из 26 элементов и argmax/argmin.
- 2017/01 Inverse Captcha ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2017/aoc_2017_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2017/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2017/aoc_2017_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2017/aoc_2017_01.cpp)) — Обе части — одна функция с параметром сдвига (1 и n/2); циклический сдвиг делается срезом строки, skip+chain или модуль…
- 2022/02 Rock Paper Scissors ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_02.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day02/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_02.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2022/aoc_2022_02.cpp)) — Обе части - таблицы 3x3: очки исхода и обратная таблица 'исход -> фигура'; индексы получаются вычитанием 'A'/'X' из бук…
- 2022/03 Rucksack Reorganization ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2022/aoc_2022_03.cpp)) — Общий элемент = пересечение множеств символов; приоритет = ord(c) - ord('a') + 1 (+26 для заглавных).
- 2023/01 Trebuchet?! ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2023/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2023/aoc_2023_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_01.cpp)) — Искать не цифры подряд, а минимум/максимум позиции среди всех игл сразу: перекрытия вида eightwo не мешают, потому что…
- 2024/04 Ceres Search ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2024/src/aoc_2024_04.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_04.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_04.cpp)) — Часть 2 ищется по центральной 'A' и 4 поворотам пары диагоналей; коды 'M' и 'S' отличаются на 6, поэтому достаточно abs…
<!-- /AUTO -->



<a id="alg-string_ops"></a>
### Строковые преобразования

**Сигналы.** Перевернуть, заменить, отрезать префикс, соединить, сравнить без учёта регистра.

**Рецепт.** `chars().rev().collect()`, `replace(a, b)`, `strip_prefix`, `strip_suffix`, `starts_with`,
`to_lowercase`, `join`, `format!`.

**У автора.**
<!-- AUTO:algos:string_ops -->
- 2023/12 Hot Springs ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_12.py)) — Свободные точки распределяются по k+1 промежуткам между блоками (m лишних точек); для part 2 нужен memo/DP по (позиция,…
- 2015/05 Doesn't He Have Intern-Elves For This? ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_05.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day05/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_05.cpp)) — Непересекающаяся пара: достаточно помнить индекс первого вхождения каждой пары и сравнивать с index-1; 'xyx' — это прос…
- 2015/08 Matchsticks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_08.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day08/src/main.rs)) — Строку не нужно реально декодировать/кодировать — достаточно посчитать разницу длин по правилам: escape-флаг + один про…
- 2015/10 Elves Look, Elves Say ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_10.py)) — itertools.groupby — готовый run-length encoder, одна итерация — генераторное выражение; длина растёт примерно в 1.3 раз…
- 2015/11 Corporate Policy ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_11.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_11.c)) — Не нужно генерировать всех кандидатов: инкремент одометра с пропуском i/o/l + проверка regex-ами сразу находит следующи…
- 2016/05 How About a Nice Game of Chess? ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_05.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day05/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_05.c)) — Условие зависит только от префикса хэша; собственный MD5 в C проверяет первые байты дайджеста (buf[0]==0 && buf[1]==0 &…
- 2016/07 Internet Protocol Version 7 ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_07.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_07.c)) — Разделить строку на два «канала» (supernet / hypernet); перекрывающиеся ABA ловятся lookahead (?=(...)) в Python и ручн…
- 2018/05 Alchemical Reduction ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day05/src/lib.rs)) — Реагирующая пара — одна буква в разных регистрах: (a ^ b) == 0x20; стек обрабатывает каскадные реакции (abBA) за один п…
- 2020/04 Passport Processing ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_04.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_04.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_04.cpp)) — Пустая строка разделяет паспорта; проверки выносятся в набор мелких функций-валидаторов, а диапазоны фиксированной длин…
- 2021/14 Extended Polymerization ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_14.py)) — Строка растёт экспоненциально, но достаточно считать количество каждой пары букв: вставка C в AB переводит вес пары AB…
- 2022/10 Cathode-Ray Tube ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_10.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day10/src/lib.rs)) — addx занимает 2 такта, а X меняется после них: достаточно держать X неизменным в течение wait (1|2) тактов инструкции;…
- 2023/06 Wait For It ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_06.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2023/aoc_2023_06.c)) — Число способов выиграть — количество целых между корнями параболы h*(T-h) > D, закрытая формула вместо перебора; склейк…
- 2025/03 Lobby ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day03/src/part2.rs)) — Наибольшее число набирается жадно: каждая следующая цифра — максимум в префиксе, из которого ещё можно набрать оставшие…
- 2025/06 Trash Compactor ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day06/src/part2.rs)) — Разворот строк превращает выровненные вправо числа в выровненные влево: группы операндов разделяются цельнопробельными…
- 2015/04 The Ideal Stocking Stuffer ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_04.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day04/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_04.c)) — Проверять сырые байты digest вместо hex-строки и хэшировать префикс ключа один раз (Rust: clone() готового md5::Context…
- …и ещё 4 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `string_ops`)
<!-- /AUTO -->



<a id="alg-anagram_grouping"></a>
### Сигнатуры (анаграммы)

**Сигналы.** «Одинаковый набор букв», парольная фраза без анаграмм, группировка слов по составу.

**Рецепт.** Отсортированные буквы слова — ключ словаря; все анаграммы попадают в одну группу.

**Подводные камни.** Фразы: перед построением сигнатуры уберите пробелы и приведите регистр.

<!-- AUTO:code:seq::signature -->
```rust
/// Сигнатура слова — его буквы в алфавитном порядке: у анаграмм сигнатуры совпадают.
pub fn signature(word: &str) -> String {
    let mut letters: Vec<char> = word.chars().collect();
    letters.sort_unstable();
    letters.into_iter().collect()
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:anagram_grouping -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-grammar_expansion"></a>
### Переписывание по правилам в счётчиках пар

**Сигналы.** «Примените правила вставки 40 раз»; строка растёт экспоненциально, а спрашивают количество букв.

**Рецепт.** Строку не строить. Храните количество каждой пары соседних символов; один шаг — пересчёт пар по правилам.

**Подводные камни.** Букв на одну меньше, чем пар: отдельно запомните первую букву и при подсчёте учитывайте только вторую букву каждой пары.

<!-- AUTO:code:sim::step_pairs -->
```rust
/// Один шаг «химической» эволюции в счётчиках пар: каждая пара `AB` с правилом `AB -> C`
/// превращается в пары `AC` и `CB`, остальные пары переходят как есть.
/// Сама строка никогда не строится, поэтому 40 шагов по строке длиной в триллионы символов
/// считаются мгновенно. Чтобы получить количество букв, сложите счётчики по одной букве пары.
pub fn step_pairs(pairs: &mut HashMap<(char, char), i64>, rules: &HashMap<(char, char), char>) {
    let mut next: HashMap<(char, char), i64> = HashMap::new();
    for (&(a, b), &n) in pairs.iter() {
        match rules.get(&(a, b)) {
            Some(&c) => {
                *next.entry((a, c)).or_default() += n;
                *next.entry((c, b)).or_default() += n;
            }
            None => *next.entry((a, b)).or_default() += n,
        }
    }
    *pairs = next;
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:grammar_expansion -->
- 2015/10 Elves Look, Elves Say ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_10.py)) — itertools.groupby — готовый run-length encoder, одна итерация — генераторное выражение; длина растёт примерно в 1.3 раз…
- 2021/14 Extended Polymerization ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_14.py)) — Строка растёт экспоненциально, но достаточно считать количество каждой пары букв: вставка C в AB переводит вес пары AB…
<!-- /AUTO -->



---

## Математика

<a id="alg-math_formula"></a>
### Готовая формула и арифметика с цифрами

**Сигналы.** Сумма чисел от 1 до n, треугольные числа, «стоимость растёт как d(d+1)/2», сумма цифр числа.

**Рецепт.** Выведите формулу и подставьте: `n * (n + 1) / 2`. Для цифр — `digits()` и `digit_sum()`.

**Подводные камни.** Переполнение `i64` при произведении двух больших чисел — считайте в `i128`.
Целочисленное деление выполняйте после умножения или когда заранее известно, что результат целый.

<!-- AUTO:code:math::digits -->
```rust
/// Десятичные цифры числа (для 0 — `[0]`).
pub fn digits(n: i64) -> Vec<i64> {
    let mut n = n.unsigned_abs();
    let mut out = vec![(n % 10) as i64];
    while n >= 10 {
        n /= 10;
        out.push((n % 10) as i64);
    }
    out.reverse();
    out
}
```
<!-- /AUTO -->



<!-- AUTO:code:math::digit_sum -->
```rust
/// Сумма десятичных цифр числа.
pub fn digit_sum(n: i64) -> i64 {
    digits(n).into_iter().sum()
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:math_formula -->
- 2025/12 Christmas Tree Farm ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day12/src/part1.rs)) — Нижняя оценка площади (каждый пакет занимает ровно 9 клеток, суммарно 9 * сумма количеств) — необходимое условие, котор…
- 2021/17 Trick Shot ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_17.py)) — Симметрия: зонд с vy > 0 возвращается на y = 0 со скоростью -vy, поэтому максимальная высота зависит только от ymin; ди…
- 2022/25 Full of Hot Air ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_25.py)) — Сбалансированная base-5: остаток > 2 заменяется на остаток-5 с переносом +1; компактный трюк - if n > 2: n += 2 перед n…
- 2024/07 Bridge Repair ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_07.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_07.cpp)) — Все операторы монотонны: частичный результат > target позволяет оборвать перебор; конкатенация — a*10^(число цифр b) +…
- 2024/14 Restroom Redoubt ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_14.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_14.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_14.cpp)) — Позиция после k шагов считается по модулю без пошаговой симуляции; для части 2 автор использует эвристику 'никакие два…
- 2015/02 I Was Told There Would Be No Math ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_02.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day02/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_02.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_02.cpp)) — Наименьшая грань и наименьший периметр определяются двумя наименьшими сторонами — достаточно один раз отсортировать тро…
- 2019/01 The Tyranny of the Rocket Equation ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2019/aoc_2019_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2019/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2019/aoc_2019_01.cpp)) — Топливо для топлива убывает примерно в 3 раза за шаг — достаточно цикла или рекурсии до нулевого значения.
- 2025/01 Secret Entrance ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day01/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2025/aoc_2025_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2025/aoc_2025_01.cpp)) — Каждый шаг — арифметика по модулю 100: число прохождений нуля складывается из частного amount/100 и факта заворота норм…
<!-- /AUTO -->



<a id="alg-math_number_theory"></a>
### Теория чисел

**Сигналы.** НОД и НОК периодов, остатки по модулю, делители, степени по модулю.

**Рецепт.** `gcd`, `lcm`, `lcm_all`, `mod_pow`. НОК считайте как `a / gcd(a, b) * b` — сначала делить, чтобы не переполниться.

**Подводные камни.** НОК растёт взрывообразно: десять чисел по тридцать уже не влезают в `i64`.
В Python большие числа появляются автоматически, при переносе на Rust нужен явный `BigInt`.

<!-- AUTO:code:math::gcd -->
```rust
/// Наибольший общий делитель.
pub fn gcd(a: i64, b: i64) -> i64 {
    let (mut a, mut b) = (a.unsigned_abs(), b.unsigned_abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    i64::try_from(a).expect("gcd: результат не помещается в i64")
}
```
<!-- /AUTO -->



<!-- AUTO:code:math::lcm -->
```rust
/// Наименьшее общее кратное (следите за переполнением при больших числах).
pub fn lcm(a: i64, b: i64) -> i64 {
    if a == 0 || b == 0 {
        return 0;
    }
    let ua = a.unsigned_abs();
    let ub = b.unsigned_abs();
    let (mut x, mut y) = (ua, ub);
    while y != 0 {
        (x, y) = (y, x % y);
    }
    let res = u128::from(ua / x) * u128::from(ub);
    i64::try_from(res).expect("lcm: результат не помещается в i64")
}
```
<!-- /AUTO -->



<!-- AUTO:code:math::lcm_all -->
```rust
/// НОК всех чисел списка.
pub fn lcm_all(xs: &[i64]) -> i64 {
    if xs.contains(&0) {
        return 0;
    }
    xs.iter().copied().fold(1, lcm)
}
```
<!-- /AUTO -->



<!-- AUTO:code:math::mod_pow -->
```rust
/// `a ^ e mod m` за O(log e). Работает и для составного `m`.
pub fn mod_pow(a: i64, mut e: u64, m: i64) -> i64 {
    let m = m as i128;
    let mut result: i128 = 1 % m;
    let mut base: i128 = (a as i128).rem_euclid(m);
    while e > 0 {
        if e & 1 == 1 {
            result = result * base % m;
        }
        base = base * base % m;
        e >>= 1;
    }
    result as i64
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:math_number_theory -->
- 2020/13 Shuttle Search ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_13.c)) — Сравнения по взаимно простым id решаются инкрементально: шаг равен произведению уже согласованных модулей, поэтому обще…
- 2022/11 Monkey in the Middle ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_11.py)) — Чтобы числа не росли, worry level берётся по модулю произведения (НОК) всех делителей тестов - результат теста на делим…
- 2023/08 Haunted Wasteland ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_08.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_08.cpp)) — Призраки ходят независимо и периодично, поэтому первый достигнутый 'Z' — период; ответ = НОК периодов, а не одновременн…
- 2025/02 Gift Shop ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day02/src/part2.rs)) — Число из k повторений m-значного блока делится на 1 + 10^m + 10^(2m) + … + 10^((k-1)m): повтор проверяется остатком от…
<!-- /AUTO -->



<a id="alg-math_median_stats"></a>
### Статистика: среднее, медиана, мода

**Сигналы.** «Минимизировать суммарное отклонение», самая частая буква, медиана позиций.

**Рецепт.** Медиана минимизирует сумму расстояний, среднее — сумму квадратов отклонений, мода — `count_by`.

**Подводные камни.** При чётном числе элементов годится любой из двух средних.

<!-- AUTO:code:math::median -->
```rust
/// Медиана: элемент с номером `len / 2` после сортировки (при чётной длине — правый из двух средних).
pub fn median(xs: &mut [i64]) -> i64 {
    xs.sort_unstable();
    xs[xs.len() / 2]
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:math_median_stats -->
- 2021/10 Syntax Scoring ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_10.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_10.c)) — Обе части получаются из одного прохода со стеком: ошибка — первая несовпавшая закрывающая, автодополнение — оставшийся…
<!-- /AUTO -->



<a id="alg-math_bigint"></a>
### Большие числа

**Сигналы.** Произведения и степени не влезают в `i64`, хэши длиннее 64 бит, ответ в сотне знаков.

**Рецепт.** Крейт `num-bigint`. Если возможно — модулярная арифметика (`mod_pow`) или `i128` на время умножения.

**У автора.**
<!-- AUTO:algos:math_bigint -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-math_crt"></a>
### Китайская теорема об остатках

**Сигналы.** «Найдите наименьшее x, которое даёт остаток r1 по модулю m1, остаток r2 по модулю m2 и так далее»;
расписание автобусов со смещениями.

**Рецепт.** Соединяйте сравнения по одному: `let (r, m) = crt(r1, m1, r2, m2)?; crt(r, m, r3, m3)?` — до полного решения.

**Подводные камни.** Условие «x плюс смещение делится на id» сначала приведите к виду `x ≡ −смещение (mod id)`.
Модули не взаимно простые — решения может не быть (тогда `crt` вернёт `None`).

<!-- AUTO:code:math::crt -->
```rust
/// Китайская теорема об остатках для двух сравнений `x ≡ r1 (mod m1)` и `x ≡ r2 (mod m2)`.
/// Возвращает `(r, m)`: все решения имеют вид `x ≡ r (mod m)`; минимальное неотрицательное — `r`.
/// `None`, если решения нет (модули не взаимно простые, а остатки несовместны).
/// Результаты можно соединять последовательно: `let (r, m) = crt(r1, m1, r2, m2)?; crt(r, m, r3, m3)?`.
pub fn crt(r1: i64, m1: i64, r2: i64, m2: i64) -> Option<(i64, i64)> {
    fn mul_mod_u128(mut a: u128, mut b: u128, m: u128) -> u128 {
        if m <= 1 {
            return 0;
        }
        a %= m;
        b %= m;
        if let Some(prod) = a.checked_mul(b) {
            return prod % m;
        }
        let mut res = 0u128;
        while b > 0 {
            if b & 1 == 1 {
                res = if res >= m - a { res - (m - a) } else { res + a };
            }
            b >>= 1;
            if b > 0 {
                a = if a >= m - a { a - (m - a) } else { a + a };
            }
        }
        res
    }
    fn gcd128(mut a: i128, mut b: i128) -> i128 {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a.abs()
    }
    fn mod_inverse128(a: i128, m: i128) -> Option<i128> {
        if m <= 0 {
            return None;
        }
        let (mut old_r, mut r) = (a.rem_euclid(m), m);
        let (mut old_s, mut s) = (1i128, 0i128);
        while r != 0 {
            let q = old_r / r;
            (old_r, r) = (r, old_r - q * r);
            (old_s, s) = (s, old_s - q * s);
        }
        (old_r == 1).then(|| old_s.rem_euclid(m))
    }

    let (m1, m2) = (i128::from(m1).abs(), i128::from(m2).abs());
    if m1 == 0 || m2 == 0 {
        return None;
    }
    let (r1, r2) = (i128::from(r1).rem_euclid(m1), i128::from(r2).rem_euclid(m2));
    let g = gcd128(m1, m2);
    if (r2 - r1).rem_euclid(g) != 0 {
        return None;
    }
    let lcm = (m1 / g).checked_mul(m2)?;
    let lcm_i64 = i64::try_from(lcm).ok()?;
    let (m1g, m2g) = (m1 / g, m2 / g);
    let inv = mod_inverse128(m1g, m2g)?;
    let diff = (r2 - r1).div_euclid(g).rem_euclid(m2g);
    let t = mul_mod_u128(diff as u128, inv as u128, m2g as u128);
    let step = mul_mod_u128(m1 as u128, t, lcm as u128) as i128;
    let x = (r1 + step).rem_euclid(lcm);
    Some((x as i64, lcm_i64))
}
```
<!-- /AUTO -->



<!-- AUTO:code:math::mod_inverse -->
```rust
/// Обратный элемент по модулю: `a * x ≡ 1 (mod m)`. `None`, если НОД(a, m) ≠ 1.
pub fn mod_inverse(a: i64, m: i64) -> Option<i64> {
    if m <= 0 {
        return None;
    }
    let m128 = m as i128;
    let (mut old_r, mut r) = ((a as i128).rem_euclid(m128), m128);
    let (mut old_s, mut s) = (1i128, 0i128);
    while r != 0 {
        let q = old_r / r;
        (old_r, r) = (r, old_r - q * r);
        (old_s, s) = (s, old_s - q * s);
    }
    (old_r == 1).then(|| (old_s.rem_euclid(m128)) as i64)
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:math_crt -->
- 2020/13 Shuttle Search ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_13.c)) — Сравнения по взаимно простым id решаются инкрементально: шаг равен произведению уже согласованных модулей, поэтому обще…
<!-- /AUTO -->



<a id="alg-math_quadratic"></a>
### Квадратное уравнение

**Сигналы.** Зависимость квадратичная: площадь, время полёта по параболе. Ищется максимум или корни.

**Рецепт.** Корни — через дискриминант; максимум целочисленной параболы — в вершине, проверьте соседние целые точки.
«Наибольшее r, для которого r² ≤ n» — `integer_sqrt`.

<!-- AUTO:code:math::integer_sqrt -->
```rust
/// Наибольшее `r`, для которого `r * r <= n`.
pub fn integer_sqrt(n: i64) -> i64 {
    assert!(n >= 0, "integer_sqrt: требуется неотрицательное число");
    n.isqrt()
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:math_quadratic -->
- 2021/17 Trick Shot ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_17.py)) — Симметрия: зонд с vy > 0 возвращается на y = 0 со скоростью -vy, поэтому максимальная высота зависит только от ymin; ди…
- 2023/06 Wait For It ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_06.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2023/aoc_2023_06.c)) — Число способов выиграть — количество целых между корнями параболы h*(T-h) > D, закрытая формула вместо перебора; склейк…
<!-- /AUTO -->



<a id="alg-math_linear_system"></a>
### Система линейных уравнений

**Сигналы.** Неизвестных мало, связи линейные: цены кнопок, коэффициенты уравнений прямых.

**Рецепт.** `solve_linear` — метод Гаусса. Если коэффициенты и ответ целые, решайте в целых числах
(правило Крамера с проверкой делимости): числа с плавающей точкой теряют точность на больших значениях.

<!-- AUTO:code:math::solve_linear -->
```rust
/// Решение системы `A x = b` методом Гаусса с выбором ведущего элемента.
/// `None`, если матрица вырождена. Для точных дробей замените `f64` на рациональный тип.
pub fn solve_linear(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = b.len();
    if a.len() != n
        || a.iter()
            .any(|row| row.len() != n || row.iter().any(|x| !x.is_finite()))
        || b.iter().any(|x| !x.is_finite())
    {
        return None;
    }
    let mut m: Vec<Vec<f64>> = a
        .iter()
        .zip(b)
        .map(|(row, &r)| {
            let mut row = row.clone();
            row.push(r);
            row
        })
        .collect();
    let mut scales: Vec<f64> = a
        .iter()
        .map(|row| row.iter().fold(0.0_f64, |scale, x| scale.max(x.abs())))
        .collect();
    if scales.contains(&0.0) {
        return None;
    }
    for col in 0..n {
        let relative = |row: usize| m[row][col].abs() / scales[row];
        let pivot = (col..n).max_by(|&i, &j| relative(i).total_cmp(&relative(j)))?;
        let rel = relative(pivot);
        if !rel.is_finite() || rel <= f64::EPSILON * n as f64 {
            return None;
        }
        m.swap(col, pivot);
        scales.swap(col, pivot);
        let divisor = m[col][col];
        for value in &mut m[col][col..] {
            *value /= divisor;
        }
        let (above, rest) = m.split_at_mut(col);
        let (pivot_row, below) = rest.split_first_mut()?;
        for row in above.iter_mut().chain(below) {
            let f = row[col];
            for (value, pivot_value) in row[col..].iter_mut().zip(&pivot_row[col..]) {
                *value -= f * pivot_value;
            }
        }
    }
    let res: Vec<f64> = (0..n).map(|r| m[r][n] / m[r][r]).collect();
    if res.iter().any(|x| !x.is_finite()) {
        return None;
    }
    Some(res)
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:math_linear_system -->
- 2025/10 Factory ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day10/src/part2.rs)) — Кнопки — векторы над целыми числами: для каждой лампы сумма нажатий содержащих её кнопок должна равняться joltage; это…
- 2024/13 Claw Contraption ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_13.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_13.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_13.cpp)) — Решение 2x2 системы по Крамеру в целых числах: a = (d*Cx - b*Cy)/(a*d - b*c), b = (-c*Cx + a*Cy)/(a*d - b*c); при delta…
<!-- /AUTO -->



<a id="alg-math_polynomial"></a>
### Экстраполяция многочлена

**Сигналы.** «Следующее значение ряда»; величина шага зависит от номера шага как многочлен.

**Рецепт.** `extrapolate(ys, x)` — метод конечных разностей, все вычисления целые, `x` может быть за пределами таблицы и отрицательным.

**Подводные камни.** Верно, только если значения целые во всех целых точках.

<!-- AUTO:code:math::extrapolate -->
```rust
/// Экстраполяция последовательности многочленом минимальной степени (метод конечных разностей).
/// `ys[i] = f(i)`; возвращает `f(x)` — в том числе для `x` за пределами таблицы и для отрицательных `x`.
/// Все вычисления целочисленные: верно, если значения `f` целые во всех целых точках.
pub fn extrapolate(ys: &[i64], x: i64) -> i64 {
    let mut diff: Vec<i128> = ys.iter().map(|&y| i128::from(y)).collect();
    let mut coeffs: Vec<i128> = Vec::new(); // coeffs[k] = Δ^k f(0)
    while !diff.is_empty() && diff.iter().any(|&d| d != 0) {
        coeffs.push(diff[0]);
        diff = diff
            .windows(2)
            .map(|w| w[1].checked_sub(w[0]).expect("extrapolate: переполнение разности"))
            .collect();
    }
    // f(x) = Σ coeffs[k] * C(x, k); биномиальный коэффициент считаем рекуррентно
    let (mut sum, mut binom) = (0i128, 1i128);
    for (k, &c) in coeffs.iter().enumerate() {
        if k > 0 {
            let num = i128::from(x) - (k as i128 - 1);
            let den = k as i128;
            let (mut a, mut b) = (num.unsigned_abs(), den.unsigned_abs());
            while b != 0 {
                (a, b) = (b, a % b);
            }
            let g = a as i128;
            binom = (binom / (den / g))
                .checked_mul(num / g)
                .expect("extrapolate: переполнение биномиального коэффициента");
        }
        let term = c
            .checked_mul(binom)
            .expect("extrapolate: переполнение члена суммы");
        sum = sum
            .checked_add(term)
            .expect("extrapolate: переполнение суммы");
    }
    i64::try_from(sum).expect("extrapolate: результат не помещается в i64")
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:math_polynomial -->
- 2022/21 Monkey Math ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_21.py)) — Каждая обезьяна используется один раз, поэтому значение ветки - аффинная функция humn: двух вычислений достаточно для л…
- 2023/09 Mirage Maintenance ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_09.py)) — Следующее значение = сумма последних элементов всех строк разностей; предыдущее = свёртка первых элементов справа налев…
<!-- /AUTO -->



<a id="alg-math_matrix"></a>
### Матрицы: применение преобразования 10^18 раз

**Сигналы.** Состояние — линейная комбинация предыдущего, а шагов около 10^18.

**Рецепт.** `mat_pow` — возведение матрицы в степень за O(n³ log e).

<!-- AUTO:code:math::mat_mul -->
```rust
/// Произведение квадратных матриц по модулю `m`.
pub fn mat_mul(a: &[Vec<i64>], b: &[Vec<i64>], m: i64) -> Vec<Vec<i64>> {
    assert!(m > 0, "mat_mul: модуль должен быть положительным, получено {m}");
    let n = a.len();
    let m128 = i128::from(m);
    let mut c = vec![vec![0i64; n]; n];
    for i in 0..n {
        for j in 0..n {
            let mut acc = 0i128;
            for k in 0..n {
                let av = i128::from(a[i][k]).rem_euclid(m128);
                let bv = i128::from(b[k][j]).rem_euclid(m128);
                acc = (acc + av * bv) % m128;
            }
            c[i][j] = acc as i64;
        }
    }
    c
}
```
<!-- /AUTO -->

<!-- AUTO:code:math::mat_pow -->
```rust
/// `a ^ e` для квадратной матрицы: применить линейное преобразование `e` раз за O(n³ log e).
/// Спасает, когда шагов «10^18», а состояние — линейная комбинация предыдущего.
pub fn mat_pow(mut a: Vec<Vec<i64>>, mut e: u64, m: i64) -> Vec<Vec<i64>> {
    assert!(m > 0, "mat_pow: модуль должен быть положительным, получено {m}");
    let n = a.len();
    let mut result = vec![vec![0i64; n]; n];
    let one = 1i64.rem_euclid(m);
    for (i, row) in result.iter_mut().enumerate() {
        row[i] = one;
    }
    while e > 0 {
        if e & 1 == 1 {
            result = mat_mul(&result, &a, m);
        }
        a = mat_mul(&a, &a, m);
        e >>= 1;
    }
    result
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:math_matrix -->
- 2024/13 Claw Contraption ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_13.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_13.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_13.cpp)) — Решение 2x2 системы по Крамеру в целых числах: a = (d*Cx - b*Cy)/(a*d - b*c), b = (-c*Cx + a*Cy)/(a*d - b*c); при delta…
<!-- /AUTO -->



<a id="alg-math_probability"></a>
### Вероятность и дроби

**Сигналы.** «С какой вероятностью», точные дробные доли.

**Рецепт.** Считайте в целых числах через общий знаменатель либо в `f64`, если допустима погрешность.

**У автора.**
<!-- AUTO:algos:math_probability -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



---

## Поиск и оптимизация

<a id="alg-brute_force"></a>
### Полный перебор

**Сигналы.** Вход мал, а вариантов не более ~10^7.

**Рецепт.** Перебирайте все варианты напрямую, без ухищрений. Ориентир: 10^8 простых операций на Rust — от 0,1 до 1 секунды.

**Подводные камни.** Сначала оцените число вариантов: 20–25 элементов для перестановок уже недопустимо.
Если во второй части вход вырос в тысячи раз — ищите математику или цикл, а не ускоряйте перебор.

**У автора.**
<!-- AUTO:algos:brute_force -->
- 2021/17 Trick Shot ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_17.py)) — Симметрия: зонд с vy > 0 возвращается на y = 0 со скоростью -vy, поэтому максимальная высота зависит только от ymin; ди…
- 2022/13 Distress Signal ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_13.py)) — Сравнение удобно делать итеративно со стеком пар (prepend), а для части 2 можно не сортировать, а посчитать число пакет…
- 2023/05 If You Give A Seed A Fertilizer ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_05.py)) — Каждая карта — кусочно-постоянный сдвиг, поэтому интервал достаточно разрезать по границам диапазонов источника и сдвин…
- 2023/12 Hot Springs ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_12.py)) — Свободные точки распределяются по k+1 промежуткам между блоками (m лишних точек); для part 2 нужен memo/DP по (позиция,…
- 2025/08 Playground ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day08/src/part1.rs)) — Ближайшие 1000 связей — обрезанная кластеризация в духе Краскала: сортировка пар по расстоянию через BinaryHeap с перев…
- 2025/09 Movie Theater ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day09/src/part2.rs)) — Границы полигона достаточно проверять как n «тощих» прямоугольников между соседними точками контура; перебор по убывани…
- 2015/06 Probably a Fire Hazard ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_06.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day06/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_06.c)) — Прямоугольник — это срез (numpy) или два вложенных цикла; для 1000 команд на сетке 1000×1000 наивного обновления клеток…
- 2015/09 All in a Single Night ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_09.py)) — Городов мало, поэтому полный перебор перестановок через itertools.permutations решает обе части (TSP-путь без возврата…
- 2015/11 Corporate Policy ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_11.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_11.c)) — Не нужно генерировать всех кандидатов: инкремент одометра с пропуском i/o/l + проверка regex-ами сразу находит следующи…
- 2016/05 How About a Nice Game of Chess? ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_05.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day05/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_05.c)) — Условие зависит только от префикса хэша; собственный MD5 в C проверяет первые байты дайджеста (buf[0]==0 && buf[1]==0 &…
- 2018/05 Alchemical Reduction ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day05/src/lib.rs)) — Реагирующая пара — одна буква в разных регистрах: (a ^ b) == 0x20; стек обрабатывает каскадные реакции (abBA) за один п…
- 2018/06 Chronal Coordinates ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day06/src/lib.rs)) — Область конечна, только если точка не получила ни одной граничной клетки прямоугольника — дополнительные проходы не нуж…
- 2019/02 1202 Program Alarm ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_02.c)) — Пространство входов всего 100x100 — дешевле перебрать, чем анализировать программу; каждую попытку надо запускать на ко…
- 2020/08 Handheld Halting ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_08.c)) — Пока ip не повторился — исполняем; для части 2 достаточно инвертировать по одному jmp/nop и переигрывать симуляцию.
- 2020/09 Encoding Error ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_09.c)) — Окно фиксированной ширины проверяется перебором пар; для части 2 сумма диапазона ищется перебором с тройной вложенность…
- …и ещё 14 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `brute_force`)
<!-- /AUTO -->



<a id="alg-greedy"></a>
### Жадный выбор

**Сигналы.** «Минимальное число …», ответ получается сортировкой по одному критерию.

**Рецепт.** Отсортируйте по ключевому отношению и берите сверху. Корректность проверяется обменом:
если два соседних элемента можно поменять местами и результат улучшается — критерий неверен.

**У автора.**
<!-- AUTO:algos:greedy -->
- 2025/08 Playground ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day08/src/part1.rs)) — Ближайшие 1000 связей — обрезанная кластеризация в духе Краскала: сортировка пар по расстоянию через BinaryHeap с перев…
- 2025/03 Lobby ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day03/src/part2.rs)) — Наибольшее число набирается жадно: каждая следующая цифра — максимум в префиксе, из которого ещё можно набрать оставшие…
<!-- /AUTO -->



<a id="alg-sliding_window"></a>
### Скользящее окно

**Сигналы.** Свойство непрерывного отрезка: «самый длинный без повторов», «максимум в каждом окне».

**Рецепт.** Два указателя, окно расширяется справа и сжимается слева; каждый элемент входит и выходит один раз.

<!-- AUTO:code:seq::longest_unique_len -->
```rust
/// Длина самого длинного отрезка без повторяющихся символов (два указателя + окно).
pub fn longest_unique_len(s: &[u8]) -> usize {
    let (mut left, mut best) = (0, 0);
    let mut in_window = [false; 256];
    for (right, &c) in s.iter().enumerate() {
        while in_window[c as usize] {
            in_window[s[left] as usize] = false;
            left += 1;
        }
        in_window[c as usize] = true;
        best = best.max(right - left + 1);
    }
    best
}
```
<!-- /AUTO -->



<!-- AUTO:code:seq::sliding_max -->
```rust
/// Максимум в каждом окне длины `k` за O(n) (дек с убывающими значениями).
pub fn sliding_max(xs: &[i64], k: usize) -> Vec<i64> {
    if k == 0 {
        return Vec::new();
    }
    let mut dq: VecDeque<usize> = VecDeque::new();
    let mut out = Vec::new();
    for (i, &x) in xs.iter().enumerate() {
        while dq.back().is_some_and(|&j| xs[j] <= x) {
            dq.pop_back();
        }
        dq.push_back(i);
        if dq.front() == Some(&(i.wrapping_sub(k))) {
            dq.pop_front(); // индекс выпал из окна
        }
        if i + 1 >= k {
            out.push(xs[*dq.front().unwrap()]);
        }
    }
    out
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:sliding_window -->
- 2020/09 Encoding Error ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_09.c)) — Окно фиксированной ширины проверяется перебором пар; для части 2 сумма диапазона ищется перебором с тройной вложенность…
- 2021/01 Sonar Sweep ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2021/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2021/aoc_2021_01.cpp) [php](https://github.com/happycoder74/adventofcode/blob/e4c1e40/PHP/2021/01/aoc_2021_01.php)) — Сравнение сумм соседних окон длины k сводится к сравнению элементов на расстоянии k — общие k-1 элементов сокращаются.
- 2022/06 Tuning Trouble ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_06.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day06/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_06.c)) — k мало (4/14), поэтому достаточно проверки каждого окна на уникальность без скользящего счётчика.
<!-- /AUTO -->



<a id="alg-two_pointers"></a>
### Два указателя

**Сигналы.** Данные отсортированы; ищется пара или тройка с заданной суммой.

**Рецепт.** Сумма меньше цели — двигаем левый край вправо, больше — правый влево.

<!-- AUTO:code:seq::pair_with_sum -->
```rust
/// Пара элементов отсортированного массива с суммой `target` (индексы).
pub fn pair_with_sum(sorted: &[i64], target: i64) -> Option<(usize, usize)> {
    if sorted.is_empty() {
        return None;
    }
    let (mut l, mut r) = (0, sorted.len() - 1);
    while l < r {
        match (i128::from(sorted[l]) + i128::from(sorted[r])).cmp(&i128::from(target)) {
            Ordering::Less => l += 1,
            Ordering::Greater => r -= 1,
            Ordering::Equal => return Some((l, r)),
        }
    }
    None
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:two_pointers -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-binary_search"></a>
### Бинарный поиск по ответу

**Сигналы.** «Минимальное значение, при котором условие выполнено», а условие монотонно: сначала ложь, потом истина.

**Рецепт.** `first_true(lo, hi, pred)` — первый индекс, где предикат истинен.

**Подводные камни.** Среднее считайте как `lo + (hi - lo) / 2`; цикл `while lo < hi` не зацикливается.

<!-- AUTO:code:search::first_true -->
```rust
/// Первый индекс в `[lo, hi)`, где монотонный предикат `pred` истинен
/// (ложь…ложь, истина…истина). Если таких нет — `hi`.
pub fn first_true(lo: i64, hi: i64, mut pred: impl FnMut(i64) -> bool) -> i64 {
    let (mut lo, mut hi) = (lo, hi);
    while lo < hi {
        let mid = (i128::from(lo) + i128::from(hi)).div_euclid(2) as i64;
        if pred(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:binary_search -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-backtracking"></a>
### Бэктрекинг

**Сигналы.** Решение строится по шагам (расставить, выбрать порядок), а частичное решение можно проверить раньше полного.

**Рецепт.** Рекурсия с откатом: положить элемент, проверить частичное решение, рекурсивно продолжить, убрать элемент.

<!-- AUTO:code:search::backtrace -->
```rust
/// Бэктрекинг: перебор всех последовательностей длины `n` из значений `0..values`
/// с отсечением. `ok(prefix)` проверяет частичное решение (false — ветка отбрасывается сразу),
/// `visit(full)` вызывается для каждого полного решения.
pub fn backtrace(
    n: usize,
    values: usize,
    mut ok: impl FnMut(&[usize]) -> bool,
    mut visit: impl FnMut(&[usize]),
) {
    fn go(
        prefix: &mut Vec<usize>,
        n: usize,
        values: usize,
        ok: &mut impl FnMut(&[usize]) -> bool,
        visit: &mut impl FnMut(&[usize]),
    ) {
        if prefix.len() == n {
            visit(prefix);
            return;
        }
        for v in 0..values {
            prefix.push(v);
            if ok(prefix) {
                go(prefix, n, values, ok, visit);
            }
            prefix.pop();
        }
    }
    let mut prefix = Vec::with_capacity(n);
    go(&mut prefix, n, values, &mut ok, &mut visit);
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:backtracking -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-constraint_propagation"></a>
### Распространение ограничений

**Сигналы.** Правила отсекают варианты («поле не может быть `row`», «место 3 не может быть `B`»), вариантов у каждого объекта немного.

**Рецепт.** Множество кандидатов на каждый объект; одиночный кандидат удаляется из остальных; повторять до неподвижной точки.
Для полного решения — перебор с откатом на оставшихся кандидатах.

**У автора.**
<!-- AUTO:algos:constraint_propagation -->
- 2020/16 Ticket Translation ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_16.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_16.c)) — Для каждого поля строится маска допустимых позиций по всем валидным билетам; затем исключение: поле с единственным бито…
<!-- /AUTO -->



<a id="alg-branch_and_bound"></a>
### Отсечение по границе

**Сигналы.** Перебор с оптимумом: частичное решение уже хуже найденного.

**Рецепт.** Держите текущий лучший результат и обрывайте ветку, как только её оценка (включая оптимистичную нижнюю границу) его превышает.

**У автора.**
<!-- AUTO:algos:branch_and_bound -->
- 2024/07 Bridge Repair ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_07.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_07.cpp)) — Все операторы монотонны: частичный результат > target позволяет оборвать перебор; конкатенация — a*10^(число цифр b) +…
<!-- /AUTO -->



<a id="alg-game_search"></a>
### Поиск по дереву игры

**Сигналы.** Два игрока ходят по очереди, идеальная игра, спрашивают выигравшего или счёт.

**Рецепт.** Минимакс с мемоизацией по полной позиции (включая того, кто ходит).

**У автора.**
<!-- AUTO:algos:game_search -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-genetic_or_annealing"></a>
### Метаэвристики

**Сигналы.** Точный перебор невозможен, а приближённый ответ допустим.

**У автора.**
<!-- AUTO:algos:genetic_or_annealing -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



---

## Графы

<a id="alg-graph_build"></a>
### Построение графа

**Сигналы.** Строки вида `AA: BB, CC` или `A-B`; переходы между состояниями.

**Рецепт.** Вершины — числа (имена сопоставьте с индексами через `HashMap`), рёбра — `Vec<Vec<usize>>`.
Если соседи выводятся из состояния формулой (соседние клетки, следующие позиции) — список смежности не нужен,
достаточно замыкания `|v| Vec<T>`.

**У автора.**
<!-- AUTO:algos:graph_build -->
- 2025/11 Reactor ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day11/src/part2.rs)) — Путей астрономически много, но обязательные узлы (fft, dac) и узлы высокой степени делят граф на маленькие куски: доста…
- 2015/09 All in a Single Night ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_09.py)) — Городов мало, поэтому полный перебор перестановок через itertools.permutations решает обе части (TSP-путь без возврата…
- 2020/07 Handy Haversacks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_07.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_07.c)) — Один словарь/хэш 'цвет -> {цвет: количество}' обслуживает обе части: обратный поиск родителей и прямой рекурсивный подс…
- 2021/12 Passage Pathing ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_12.py)) — Подсчёт путей DFS-ом с копированием пути в состоянии; для части 2 достаточно одного бита «маленькая пещера уже повторял…
- 2023/08 Haunted Wasteland ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_08.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_08.cpp)) — Призраки ходят независимо и периодично, поэтому первый достигнутый 'Z' — период; ответ = НОК периодов, а не одновременн…
- 2024/05 Print Queue ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_05.cpp)) — Число последователей значения внутри update — готовый ранг позиции; сортировка (или placement) по нему даёт топологичес…
<!-- /AUTO -->



<a id="alg-bfs"></a>
### Обход в ширину (BFS)

**Сигналы.** «Минимальное число шагов», «кратчайший путь», где все шаги равны.

**Рецепт.** `bfs` — расстояния от одной вершины; `bfs_multi` — от нескольких стартовых сразу (расстояние до ближайшего);
`bfs_path` — сам путь через массив родителей.

**Подводные камни.** Помечайте вершину посещённой при добавлении в очередь, а не при извлечении — иначе одна вершина
попадёт в очередь много раз. «Расстояние до ближайшего из» — это multi-source BFS, а не цикл по всем стартам.
Если состояние сложнее позиции (позиция плюс направление, плюс собранные ключи) — вершиной становится всё состояние целиком.

<!-- AUTO:code:graph::bfs -->
```rust
/// BFS из одной вершины: расстояния (число рёбер) до всех достижимых вершин.
pub fn bfs<T, F>(start: T, neighbors: F) -> HashMap<T, i64>
where
    T: Copy + Eq + Hash,
    F: FnMut(&T) -> Vec<T>,
{
    bfs_multi(&[start], neighbors)
}
```
<!-- /AUTO -->



<!-- AUTO:code:graph::bfs_multi -->
```rust
/// BFS из нескольких стартовых вершин сразу: расстояние до ближайшего старта.
pub fn bfs_multi<T, F>(starts: &[T], mut neighbors: F) -> HashMap<T, i64>
where
    T: Copy + Eq + Hash,
    F: FnMut(&T) -> Vec<T>,
{
    let mut dist: HashMap<T, i64> = HashMap::new();
    let mut queue: VecDeque<T> = VecDeque::new();
    for &s in starts {
        if dist.insert(s, 0).is_none() {
            queue.push_back(s);
        }
    }
    while let Some(v) = queue.pop_front() {
        let d = dist[&v];
        for n in neighbors(&v) {
            if let std::collections::hash_map::Entry::Vacant(entry) = dist.entry(n) {
                entry.insert(d + 1);
                queue.push_back(n);
            }
        }
    }
    dist
}
```
<!-- /AUTO -->



<!-- AUTO:code:graph::bfs_path -->
```rust
/// Кратчайший путь от `start` до `goal` (обе вершины включены) или `None`, если цель недостижима.
pub fn bfs_path<T, F>(start: T, goal: T, mut neighbors: F) -> Option<Vec<T>>
where
    T: Copy + Eq + Hash,
    F: FnMut(&T) -> Vec<T>,
{
    let mut parent: HashMap<T, T> = HashMap::new();
    let mut seen: HashSet<T> = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(v) = queue.pop_front() {
        if v == goal {
            let mut path = vec![v];
            while let Some(&p) = parent.get(path.last().unwrap()) {
                path.push(p);
            }
            path.reverse();
            return Some(path);
        }
        for n in neighbors(&v) {
            if seen.insert(n) {
                parent.insert(n, v);
                queue.push_back(n);
            }
        }
    }
    None
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:bfs -->
- 2025/10 Factory ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day10/src/part2.rs)) — Кнопки — векторы над целыми числами: для каждой лампы сумма нажатий содержащих её кнопок должна равняться joltage; это…
- 2022/18 Boiling Boulders ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_18.py)) — Внешняя поверхность = грани, соседствующие с достижимым извне воздухом; воздух помечается flood fill от угла бокса, рас…
- 2022/12 Hill Climbing Algorithm ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_12.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_12.c)) — Часть 2 - просто multi-source BFS: положить в очередь все клетки 'a' (альтернатива - обратный BFS от E с обратным огран…
<!-- /AUTO -->



<a id="alg-dfs"></a>
### Обход в глубину (DFS)

**Сигналы.** «Достигаемо ли», «сколько областей», порядок обработки с зависимостями, перебор путей.

**Рецепт.** `dfs_preorder` — итеративный обход со стеком; для дерева или маленького графа удобна рекурсия.

**Подводные камни.** Глубина рекурсии на большом графе приводит к переполнению стека — используйте явный `Vec`-стек.

<!-- AUTO:code:graph::dfs_preorder -->
```rust
/// Вершины в порядке обхода в глубину (preorder), каждая один раз.
pub fn dfs_preorder<T, F>(start: T, mut neighbors: F) -> Vec<T>
where
    T: Copy + Eq + Hash,
    F: FnMut(&T) -> Vec<T>,
{
    let mut seen: HashSet<T> = HashSet::new();
    let mut order = Vec::new();
    let mut stack = vec![start];
    while let Some(v) = stack.pop() {
        if !seen.insert(v) {
            continue;
        }
        order.push(v);
        for n in neighbors(&v).into_iter().rev() {
            if !seen.contains(&n) {
                stack.push(n);
            }
        }
    }
    order
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:dfs -->
- 2025/11 Reactor ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day11/src/part2.rs)) — Путей астрономически много, но обязательные узлы (fft, dac) и узлы высокой степени делят граф на маленькие куски: доста…
- 2020/07 Handy Haversacks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_07.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_07.c)) — Один словарь/хэш 'цвет -> {цвет: количество}' обслуживает обе части: обратный поиск родителей и прямой рекурсивный подс…
- 2021/12 Passage Pathing ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_12.py)) — Подсчёт путей DFS-ом с копированием пути в состоянии; для части 2 достаточно одного бита «маленькая пещера уже повторял…
- 2024/10 Hoof It ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_10.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_10.cpp)) — Высота строго растёт на 1, поэтому циклов нет и путь короче 9 шагов: часть 1 — достижимость (set), часть 2 — подсчёт пу…
<!-- /AUTO -->



<a id="alg-flood_fill"></a>
### Заливка: связные области

**Сигналы.** Области одинакового символа, бассейны, замкнутые контуры, «внутри или снаружи».

**Рецепт.** `regions4` — все связные области по 4-связности. «Снаружи контура» — залить от края сетки и посчитать клетки, которых заливка не достигла.

<!-- AUTO:code:grid::regions4 -->
```rust
/// Связные области одинакового символа (4-связность): список множеств клеток.
pub fn regions4(g: &Grid) -> Vec<Vec<(i64, i64)>> {
    let mut seen = vec![false; g.w * g.h];
    let mut out = Vec::new();
    for y in 0..g.h as i64 {
        for x in 0..g.w as i64 {
            if seen[g.index(x, y)] {
                continue;
            }
            let c = g.get(x, y, ' ');
            let mut region = Vec::new();
            let mut stack = vec![(x, y)];
            seen[g.index(x, y)] = true;
            while let Some(p) = stack.pop() {
                region.push(p);
                for n in neighbors4(g, p) {
                    if !seen[g.index(n.0, n.1)] && g.get(n.0, n.1, ' ') == c {
                        seen[g.index(n.0, n.1)] = true;
                        stack.push(n);
                    }
                }
            }
            out.push(region);
        }
    }
    out
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:flood_fill -->
- 2022/18 Boiling Boulders ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_18.py)) — Внешняя поверхность = грани, соседствующие с достижимым извне воздухом; воздух помечается flood fill от угла бокса, рас…
- 2023/10 Pipe Maze ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_10.py)) — Идя по циклу с направлением, клетки слева и справа от сегмента всегда принадлежат одной и той же области (внутренней ил…
- 2024/12 Garden Groups ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_12.c)) — Регионы — компоненты связности одноцветных клеток (flood fill); периметр = число сторон клеток, у которых сосед другого…
- 2025/07 Laboratories ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day07/src/part2.rs)) — Число путей экспоненциально, но счётчики лучей складываются в узлах — достаточно одной HashMap<столбец -> количество> н…
- 2021/09 Smoke Basin ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_09.py)) — Локальный минимум ищется векторно через df - df.shift по 4 направлениям; бассейны — компоненты связности, ограниченные…
<!-- /AUTO -->



<a id="alg-dijkstra"></a>
### Дейкстра

**Сигналы.** Кратчайший путь, где шаги имеют разную неотрицательную стоимость.

**Рецепт.** `dijkstra` с кучей; устаревшие записи в куче пропускаются сравнением с текущим расстоянием.

**Подводные камни.** `BinaryHeap` в Rust — куча с максимумом: оборачивайте в `Reverse`. Веса должны быть неотрицательными.
Если все веса единичные — нужен BFS, он проще и быстрее.

<!-- AUTO:code:graph::dijkstra -->
```rust
/// Дейкстра: расстояния от `start`; веса рёбер неотрицательные.
/// `neighbors` возвращает `(сосед, вес ребра)`.
pub fn dijkstra<T, F>(start: T, mut neighbors: F) -> HashMap<T, i64>
where
    T: Copy + Eq + Hash + Ord,
    F: FnMut(&T) -> Vec<(T, i64)>,
{
    let mut dist: HashMap<T, i64> = HashMap::from([(start, 0)]);
    let mut heap: BinaryHeap<Reverse<(i64, T)>> = BinaryHeap::from([Reverse((0, start))]);
    while let Some(Reverse((d, v))) = heap.pop() {
        if d > dist[&v] {
            continue; // устаревшая запись в куче
        }
        for (n, w) in neighbors(&v) {
            assert!(w >= 0, "dijkstra: отрицательный вес ребра ({w})");
            let nd = d
                .checked_add(w)
                .expect("dijkstra: переполнение расстояния i64");
            if dist.get(&n).is_none_or(|&cur| nd < cur) {
                dist.insert(n, nd);
                heap.push(Reverse((nd, n)));
            }
        }
    }
    dist
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:dijkstra -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-a_star"></a>
### A*

**Сигналы.** Как Дейкстра, но известна оценка оставшегося расстояния до цели.

**Рецепт.** Приоритет в куче — пройденное расстояние плюс оценка до цели. Оценка не должна превышать настоящее расстояние.

**У автора.**
<!-- AUTO:algos:a_star -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-topological_sort"></a>
### Топологическая сортировка

**Сигналы.** Зависимости без циклов: «сначала A, потом B», порядок сборки, порядок вычисления выражений.

**Рецепт.** `toposort` (алгоритм Кана): вершина уходит в очередь, когда все её предшественники обработаны.
`None` означает, что в графе есть цикл.

<!-- AUTO:code:graph::toposort -->
```rust
/// Топологическая сортировка (алгоритм Кана): `edges(v)` — куда идут рёбра из `v`,
/// то есть `v` должно быть обработано раньше своих соседей. `None`, если есть цикл.
pub fn toposort<T, F>(nodes: &[T], edges: F) -> Option<Vec<T>>
where
    T: Copy + Eq + Hash,
    F: Fn(&T) -> Vec<T>,
{
    let mut indeg: HashMap<T, usize> = HashMap::new();
    let nodes = nodes
        .iter()
        .copied()
        .filter(|&v| indeg.insert(v, 0).is_none())
        .collect::<Vec<_>>();
    for &v in &nodes {
        for u in edges(&v) {
            if let Some(d) = indeg.get_mut(&u) {
                *d += 1;
            }
        }
    }
    let mut queue: VecDeque<T> = nodes.iter().filter(|&&n| indeg[&n] == 0).copied().collect();
    let mut order = Vec::with_capacity(nodes.len());
    while let Some(v) = queue.pop_front() {
        order.push(v);
        for u in edges(&v) {
            if let Some(d) = indeg.get_mut(&u) {
                *d -= 1;
                if *d == 0 {
                    queue.push_back(u);
                }
            }
        }
    }
    (order.len() == nodes.len()).then_some(order)
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:topological_sort -->
- 2024/05 Print Queue ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_05.cpp)) — Число последователей значения внутри update — готовый ранг позиции; сортировка (или placement) по нему даёт топологичес…
<!-- /AUTO -->



<a id="alg-union_find"></a>
### DSU (union-find)

**Сигналы.** Объединение множеств по мере чтения рёбер, вопросы «в одном ли множестве», подсчёт компонент.

**Рецепт.** `Dsu::union` почти за O(1); `count()` — число множеств.

<!-- AUTO:code:graph::Dsu -->
```rust
/// DSU (система непересекающихся множеств): «объединить» и «в одном ли множестве» почти за O(1).
#[derive(Clone, Debug)]
pub struct Dsu {
    parent: Vec<usize>,
    rank: Vec<u8>,
    count: usize,
}

impl Dsu {
    pub fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
            count: n,
        }
    }

    /// Представитель множества, в котором лежит `x`.
    pub fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            self.parent[x] = self.parent[self.parent[x]]; // сжатие пути вдвое
            x = self.parent[x];
        }
        x
    }

    /// Возвращает `true`, если множества действительно объединились (были разными).
    pub fn union(&mut self, a: usize, b: usize) -> bool {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return false;
        }
        self.count -= 1;
        if self.rank[ra] < self.rank[rb] {
            self.parent[ra] = rb;
        } else {
            self.parent[rb] = ra;
            if self.rank[ra] == self.rank[rb] {
                self.rank[ra] += 1;
            }
        }
        true
    }

    /// Текущее число множеств.
    pub fn count(&self) -> usize {
        self.count
    }
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:union_find -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-scc"></a>
### Компоненты сильной связности

**Сигналы.** Ориентированный граф с циклами, упрощение графа перед ДП.

**Рецепт.** Алгоритм Тарьяна или Косарайю; каждую компоненту схлопните в одну вершину — получится DAG.

**У автора.**
<!-- AUTO:algos:scc -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-mst"></a>
### Минимальное остовное дерево

**Сигналы.** Соединить всё минимальным суммарным весом рёбер.

**Рецепт.** Алгоритм Краскала: сортировка рёбер по весу, добавление ребра через DSU, если оно соединяет разные множества.

**У автора.**
<!-- AUTO:algos:mst -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-max_flow"></a>
### Максимальный поток

**Сигналы.** Пропускные способности рёбер, «провезти максимум».

**У автора.**
<!-- AUTO:algos:max_flow -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-graph_contraction"></a>
### Сжатие графа

**Сигналы.** Вершин очень много, а важных (развилок, особых узлов) мало.

**Рецепт.** Сверните цепочки вершин степени 2, оставив развилки и особые узлы, и считайте на маленьком графе.

**У автора.**
<!-- AUTO:algos:graph_contraction -->
- 2025/11 Reactor ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day11/src/part2.rs)) — Путей астрономически много, но обязательные узлы (fft, dac) и узлы высокой степени делят граф на маленькие куски: доста…
<!-- /AUTO -->



---

## Динамическое программирование

Общее правило: если ответ для состояния выражается через ответы для меньших состояний и одно состояние
встречается многократно — это ДП. Перебор без кэша в таких задачах экспоненциален.

<a id="alg-dp_memo"></a>
### ДП сверху: рекурсия с кэшем

**Сигналы.** Число путей, число способов набрать сумму, «лучший результат из этой позиции».

**Рецепт.** Рекурсивная функция принимает состояние и изменяемый словарь-кэш: проверить кэш, вычислить, записать.

**Подводные камни.** Ключом должно быть всё, что влияет на результат: позиция, счётчики, флаги.

<!-- AUTO:code:dp::count_paths_memo -->
```rust
/// Мемоизация рекурсии: кэш живёт снаружи, ключ — состояние.
/// Здесь — число путей из вершины `v` в `goal` по рёбрам `edges` (граф без циклов).
/// Глубина стека пропорциональна длине пути. Для длинного пути используйте count_paths_dag.
/// Для любой задачи «значение от состояния» копируйте схему: проверил кэш → вычислил → записал.
pub fn count_paths_memo(edges: &[Vec<usize>], start: usize, goal: usize) -> i64 {
    fn go(v: usize, goal: usize, edges: &[Vec<usize>], memo: &mut HashMap<usize, i64>) -> i64 {
        if let Some(&r) = memo.get(&v) {
            return r;
        }
        let r = if v == goal {
            1
        } else {
            edges
                .get(v)
                .map_or(0, |ns| ns.iter().map(|&n| go(n, goal, edges, memo)).sum())
        };
        memo.insert(v, r);
        r
    }
    go(start, goal, edges, &mut HashMap::new())
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:dp_memo -->
- 2024/11 Plutonian Pebbles ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_11.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_11.cpp)) — Считать не список камней, а число камней после t миганий для одного камня с memo по (stone, times) — состояний мало, эк…
<!-- /AUTO -->



<a id="alg-dp_table"></a>
### ДП снизу: таблица

**Сигналы.** Состояние — это индексы, и порядок обработки ясен заранее: вершины в топологическом порядке, строки и столбцы сетки.

**Рецепт.** `count_paths_dag` обрабатывает вершины в обратном топологическом порядке.
`min_path_sum` хранит одну строку таблицы: `d[x]` — ответ для текущей строки, а до обновления — для клетки сверху.

<!-- AUTO:code:dp::count_paths_dag -->
```rust
/// Та же задача без рекурсии: вершины обрабатываются в обратном топологическом порядке.
/// Возвращает число путей в `goal` из каждой вершины `0..edges.len()`.
pub fn count_paths_dag(edges: &[Vec<usize>], goal: usize) -> Vec<i64> {
    let nodes: Vec<usize> = (0..edges.len()).collect();
    let order = crate::graph::toposort(&nodes, |&v| edges.get(v).cloned().unwrap_or_default())
        .expect("граф должен быть без циклов");
    let mut ways = vec![0i64; edges.len()];
    if let Some(slot) = ways.get_mut(goal) {
        *slot = 1;
    }
    for &v in order.iter().rev() {
        if v == goal {
            continue;
        }
        ways[v] = edges.get(v).map_or(0, |ns| {
            ns.iter()
                .map(|&n| ways.get(n).copied().unwrap_or_else(|| i64::from(n == goal)))
                .sum()
        });
    }
    ways
}
```
<!-- /AUTO -->



<!-- AUTO:code:dp::min_path_sum -->
```rust
/// Минимальная сумма пути из левого верхнего угла в правый нижний (ходы вправо и вниз).
/// Образец табличного ДП: строка `d[x]` — ответ для текущей строки сетки.
pub fn min_path_sum(grid: &[Vec<i64>]) -> i64 {
    let w = grid[0].len();
    let mut d = vec![i64::MAX; w];
    for (y, row) in grid.iter().enumerate() {
        for (x, &c) in row.iter().enumerate() {
            d[x] = c + match (x, y) {
                (0, 0) => 0,
                (0, _) => d[x],          // прийти можно только сверху
                (_, 0) => d[x - 1],      // прийти можно только слева
                _ => d[x - 1].min(d[x]), // до обновления d[x] — это клетка сверху
            };
        }
    }
    d[w - 1]
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:dp_table -->
- 2025/07 Laboratories ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day07/src/part2.rs)) — Число путей экспоненциально, но счётчики лучей складываются в узлах — достаточно одной HashMap<столбец -> количество> н…
- 2021/06 Lanternfish ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_06.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_06.c)) — Рыбы с одинаковым таймером неразличимы: храним счётчики по 9 возрастам, а не список рыб; сдвиг массива заменён вращение…
- 2021/14 Extended Polymerization ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_14.py)) — Строка растёт экспоненциально, но достаточно считать количество каждой пары букв: вставка C в AB переводит вес пары AB…
<!-- /AUTO -->



<a id="alg-dp_bitmask"></a>
### ДП по битовой маске

**Сигналы.** Состояние содержит подмножество не более чем из двадцати элементов: собранные ключи, посещённые города, использованные предметы.

**Рецепт.** Подмножество — целое число, установленный бит означает, что элемент выбран. Переход — добавление одного элемента.

**У автора.**
<!-- AUTO:algos:dp_bitmask -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-dp_probability"></a>
### ДП по вероятностям

**Сигналы.** Распределение вероятностей по состояниям, математическое ожидание через N шагов.

**Рецепт.** Таблица «состояние — вероятность» пересчитывается по переходам; сумма по всем состояниям всегда равна единице.

**У автора.**
<!-- AUTO:algos:dp_probability -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



---

## Симуляция и автоматы

<a id="alg-simulate_steps"></a>
### Пошаговая симуляция

**Сигналы.** «Повторяйте шаги, пока …»; состояние процесса меняется по явным правилам.

**Рецепт.** Один шаг — одна функция от старого состояния к новому; цикл — снаружи. Останавливайтесь по условию задачи, а не по числу шагов.

**Подводные камни.** Полное копирование состояния на каждом шаге дороже самого шага. Если шагов очень много — переходите к поиску цикла.

**У автора.**
<!-- AUTO:algos:simulate_steps -->
- 2020/17 Conway Cubes ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_17.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_17.cpp)) — Ключ-индекс по (x,y,z,w) в плотном массиве (C) или бит-упакованный ключ (x<<24 | y<<16 | z<<8 | w) в unordered_map (C++…
- 2021/17 Trick Shot ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_17.py)) — Симметрия: зонд с vy > 0 возвращается на y = 0 со скоростью -vy, поэтому максимальная высота зависит только от ymin; ди…
- 2022/11 Monkey in the Middle ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_11.py)) — Чтобы числа не росли, worry level берётся по модулю произведения (НОК) всех делителей тестов - результат теста на делим…
- 2022/20 Grove Positioning System ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_20.py)) — Пары (число, индекс) нужны из-за дубликатов; перемещение элемента на k позиций по кругу - rotate/popleft/rotate/appendl…
- 2024/15 Warehouse Woes ([cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_15.cpp)) — Часть 1: цепочку не нужно двигать целиком — достаточно найти свободную клетку за ней и протащить swap-ами; часть 2 треб…
- 2015/06 Probably a Fire Hazard ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_06.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day06/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_06.c)) — Прямоугольник — это срез (numpy) или два вложенных цикла; для 1000 команд на сетке 1000×1000 наивного обновления клеток…
- 2015/10 Elves Look, Elves Say ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_10.py)) — itertools.groupby — готовый run-length encoder, одна итерация — генераторное выражение; длина растёт примерно в 1.3 раз…
- 2016/08 Two-Factor Authentication ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_08.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_08.c)) — Часть 2 не требует нового кода — достаточно вывести итоговую сетку символами и прочитать буквы.
- 2017/03 Spiral Memory ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2017/aoc_2017_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2017/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2017/aoc_2017_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2017/aoc_2017_03.cpp)) — Формула не нужна: правило поворота по знакам и модулям x, y даёт координаты шаг за шагом, а словарь координата -> значе…
- 2020/15 Rambunctious Recitation ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_15.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_15.cpp)) — Массив numbers[value] = последний ход даёт O(1) доступ к предыдущему вхождению; 30 млн ходов — линейная симуляция, а не…
- 2021/04 Giant Squid ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_04.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_04.c)) — Пометку можно хранить прямо в клетке (-1): сумма строки/столбца -5 сигнализирует о бинго, а сумма неотмеченных = сумма…
- 2021/06 Lanternfish ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_06.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_06.c)) — Рыбы с одинаковым таймером неразличимы: храним счётчики по 9 возрастам, а не список рыб; сдвиг массива заменён вращение…
- 2021/13 Transparent Origami ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_13.py)) — Сгиб вдоль оси = отражение одной половины и наложение (сумма / логическое ИЛИ) на другую; координаты достаточно хранить…
- 2022/09 Rope Bridge ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_09.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day09/src/lib.rs)) — Одно правило покрывает все случаи: если |dx| > 1 или |dy| > 1, хвост сдвигается на (sign(dx), sign(dy)); длина верёвки…
- 2022/10 Cathode-Ray Tube ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_10.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day10/src/lib.rs)) — addx занимает 2 такта, а X меняется после них: достаточно держать X неизменным в течение wait (1|2) тактов инструкции;…
- …и ещё 8 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `simulate_steps`)
<!-- /AUTO -->



<a id="alg-state_machine"></a>
### Конечный автомат

**Сигналы.** Поведение описывается состояниями и переходами: глубина скобок, переключатели `do` и `don't`, направление взора.

**Рецепт.** Переменная состояния и `match` по текущему символу; состояние меняется, результат накапливается.

**У автора.**
<!-- AUTO:algos:state_machine -->
- 2023/10 Pipe Maze ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_10.py)) — Идя по циклу с направлением, клетки слева и справа от сегмента всегда принадлежат одной и той же области (внутренней ил…
- 2015/08 Matchsticks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_08.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day08/src/main.rs)) — Строку не нужно реально декодировать/кодировать — достаточно посчитать разницу длин по правилам: escape-флаг + один про…
- 2018/04 Repose Record ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day04/src/lib.rs) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_04.cpp)) — Строки приходят перемешанными — сортировка по таймстампу делает события последовательными, дальше линейный FSM-проход;…
- 2022/10 Cathode-Ray Tube ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_10.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day10/src/lib.rs)) — addx занимает 2 такта, а X меняется после них: достаточно держать X неизменным в течение wait (1|2) тактов инструкции;…
- 2024/03 Mull It Over ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2024/src/aoc_2024_03.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_03.c)) — Один regex с альтернативой mul|do|don't сохраняет порядок инструкций; остаётся флаг enabled, который живёт между строка…
<!-- /AUTO -->



<a id="alg-vm_interpreter"></a>
### Интерпретатор и виртуальная машина

**Сигналы.** На входе программа для выдуманной машины: коды операций, режимы адресации, память.

**Рецепт.** Массив памяти, указатель команд, `match` по коду операции. Память выделяйте с запасом сразу.
Для повторных запусков пишите функцию `run(program, input) -> output` и не мутируйте исходную программу.

**Подводные камни.** Выход за пределы памяти при записи; выполнение изменённой копии программы вместо исходной.

**У автора.**
<!-- AUTO:algos:vm_interpreter -->
- 2020/14 Docking Data ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_14.c)) — Маска — 36 бит; в части 2 каждый X удваивает число адресов (2^X адресов), а память адрес -> значение держится в хэш-таб…
- 2019/02 1202 Program Alarm ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_02.c)) — Пространство входов всего 100x100 — дешевле перебрать, чем анализировать программу; каждую попытку надо запускать на ко…
- 2019/05 Sunny with a Chance of Asteroids ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_05.c)) — Одна VM покрывает обе части — меняется только вход (1 -> 5); VM останавливается на первом ненулевом выводе, поэтому пос…
- 2020/08 Handheld Halting ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_08.c)) — Пока ip не повторился — исполняем; для части 2 достаточно инвертировать по одному jmp/nop и переигрывать симуляцию.
<!-- /AUTO -->



<a id="alg-cellular_automaton"></a>
### Клеточный автомат

**Сигналы.** Новое состояние клетки зависит от соседей; просят число шагов до стабилизации.

**Рецепт.** `step_grid` строит новую сетку по старой. `count_around` считает нужных соседей с учётом или без учёта диагоналей.

**Подводные камни.** Обновляйте все клетки одновременно: если писать в ту же сетку, результат зависит от порядка обхода.
Искать «в линии видимости до края» удобнее не счётчиком соседей, а лучом `ray` (раздел про сетки).

<!-- AUTO:code:grid::count_around -->
```rust
/// Число клеток `c` в округе `(x, y)` в пределах сетки; `diag` — учитывать диагонали.
pub fn count_around(g: &Grid, p: (i64, i64), c: char, diag: bool) -> i64 {
    let dirs: &[(i64, i64)] = if diag { &DIRS8 } else { &DIRS4 };
    dirs.iter()
        .filter(|&&(dx, dy)| {
            let Some(x) = p.0.checked_add(dx) else {
                return false;
            };
            let Some(y) = p.1.checked_add(dy) else {
                return false;
            };
            g.in_bounds(x, y) && g.get(x, y, ' ') == c
        })
        .count() as i64
}
```
<!-- /AUTO -->



<!-- AUTO:code:grid::step_grid -->
```rust
/// Один шаг клеточного автомата: каждая новая клетка вычисляется по СТАРОЙ сетке,
/// все клетки меняются одновременно.
pub fn step_grid(g: &Grid, f: impl Fn(&Grid, (i64, i64), char) -> char) -> Grid {
    let mut out = g.clone();
    for y in 0..g.h as i64 {
        for x in 0..g.w as i64 {
            let c = g.get(x, y, ' ');
            out.set(x, y, f(g, (x, y), c));
        }
    }
    out
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:cellular_automaton -->
- 2020/17 Conway Cubes ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_17.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_17.cpp)) — Ключ-индекс по (x,y,z,w) в плотном массиве (C) или бит-упакованный ключ (x<<24 | y<<16 | z<<8 | w) в unordered_map (C++…
- 2020/11 Seating System ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_11.c)) — Классический клеточный автомат с двойной буферизацией и флагом изменений; часть 2 меняет только подсчёт соседей (лучи д…
- 2021/11 Dumbo Octopus ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_11.py)) — Цикл while (arr > 9).any() с пакетной обработкой новых вспышек заменяет очередь: вспыхнувшие обнуляются и исключаются и…
<!-- /AUTO -->



<a id="alg-parallel_update"></a>
### Параллельное обновление

**Сигналы.** «Все клетки меняются одновременно».

**Рецепт.** То же, что клеточный автомат: новая сетка вычисляется только по старой.

**У автора.**
<!-- AUTO:algos:parallel_update -->
- 2020/17 Conway Cubes ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_17.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_17.cpp)) — Ключ-индекс по (x,y,z,w) в плотном массиве (C) или бит-упакованный ключ (x<<24 | y<<16 | z<<8 | w) в unordered_map (C++…
- 2020/11 Seating System ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_11.c)) — Классический клеточный автомат с двойной буферизацией и флагом изменений; часть 2 меняет только подсчёт соседей (лучи д…
- 2021/11 Dumbo Octopus ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_11.py)) — Цикл while (arr > 9).any() с пакетной обработкой новых вспышек заменяет очередь: вспыхнувшие обнуляются и исключаются и…
<!-- /AUTO -->



<a id="alg-fixed_point"></a>
### Итерация до неподвижной точки

**Сигналы.** «Повторяйте, пока ничего не меняется»: распространение ограничений, оседание объектов.

**Рецепт.** `fixpoint` повторяет шаг, пока состояние не совпадёт с предыдущим.

<!-- AUTO:code:sim::fixpoint -->
```rust
/// Итерации `step`, пока состояние не перестанет меняться. Возвращает `(состояние, число шагов)`.
pub fn fixpoint<T, F>(start: T, mut step: F) -> (T, i64)
where
    T: Eq + Clone,
    F: FnMut(T) -> T,
{
    let mut cur = start;
    let mut n = 0;
    loop {
        let next = step(cur.clone());
        if next == cur {
            return (cur, n);
        }
        cur = next;
        n += 1;
    }
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:fixed_point -->
- 2021/18 Snailfish ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_18.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_18.c)) — Вместо двоичного дерева — плоский список листьев с глубиной: explode/split — локальные операции вставки/удаления над со…
- 2015/07 Some Assembly Required ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_07.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day07/src/main.rs)) — Явная топологическая сортировка не нужна: очередь с возвратом неразрешённых инструкций в конец сходится не более чем за…
- 2020/11 Seating System ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_11.c)) — Классический клеточный автомат с двойной буферизацией и флагом изменений; часть 2 меняет только подсчёт соседей (лучи д…
- 2021/11 Dumbo Octopus ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_11.py)) — Цикл while (arr > 9).any() с пакетной обработкой новых вспышек заменяет очередь: вспыхнувшие обнуляются и исключаются и…
- 2025/04 Printing Department ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day04/src/part2.rs)) — Разреженное множество координат вместо матрицы: соседство проверяется 9 lookup'ами в HashSet, а каскад — это fixed poin…
<!-- /AUTO -->



<a id="alg-cycle_detection"></a>
### Поиск цикла

**Сигналы.** «Повторите 265016538374465 раз»; состояние детерминированно повторяется.

**Рецепт.** `find_cycle` запоминает каждое состояние и возвращает длину бесциклового начала и период.
`cycle_index` пересчитывает огромный номер шага в номер внутри цикла, до которого можно дойти прямыми шагами.

**Подводные камни.** Состояние должно быть полным: всё, что влияет на следующий шаг, входит в ключ.
Если спрашивают не состояние, а величину от него — она тоже периодична.

<!-- AUTO:code:sim::find_cycle -->
```rust
/// Поиск цикла в последовательности состояний `s[i+1] = step(s[i])`.
/// Возвращает `(prefix, period)`: состояния с индексами `prefix..` повторяются с периодом `period`.
/// Память O(prefix + period) — для олимпиадных размеров этого достаточно.
pub fn find_cycle<T, F>(start: T, mut step: F) -> (i64, i64)
where
    T: Eq + Hash + Clone,
    F: FnMut(T) -> T,
{
    let mut seen: HashMap<T, i64> = HashMap::from([(start.clone(), 0)]);
    let mut cur = start;
    let mut i = 0;
    loop {
        cur = step(cur);
        i += 1;
        if let Some(&first) = seen.get(&cur) {
            return (first, i - first);
        }
        seen.insert(cur.clone(), i);
    }
}
```
<!-- /AUTO -->



<!-- AUTO:code:sim::cycle_index -->
```rust
/// Индекс состояния внутри цикла, соответствующий «огромному» шагу `n`:
/// состояние `n` равно состоянию `cycle_index(n)`, которое можно получить прямыми шагами от старта.
pub fn cycle_index(prefix: i64, period: i64, n: i64) -> i64 {
    if n < prefix {
        n
    } else {
        (n - prefix) % period + prefix
    }
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:cycle_detection -->
- 2020/08 Handheld Halting ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_08.c)) — Пока ip не повторился — исполняем; для части 2 достаточно инвертировать по одному jmp/nop и переигрывать симуляцию.
- 2024/06 Guard Gallivant ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_06.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_06.cpp)) — Препятствие имеет смысл ставить только на клетках пути из части 1; зацикливание — повтор пары (позиция, направление), а…
- 2018/01 Chronal Calibration ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2018/aoc_2018_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_01.cpp)) — Сумма за период может быть отрицательной, поэтому повтор не обязательно встречается в первом проходе — нужно множество…
<!-- /AUTO -->



<a id="alg-fast_forward"></a>
### Скачок к огромному числу шагов

**Сигналы.** Число шагов порядка миллиардов и больше.

**Рецепт.** Найдите период и перейдите к нужному шагу внутри цикла; если величина растёт линейно или квадратично — выведите формулу.

**У автора.**
<!-- AUTO:algos:fast_forward -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-game_sim"></a>
### Симуляция игры

**Сигналы.** Раунды, ходы, подсчёт очков по правилам: бинго, крабовые чашки, бои корабликов.

**Рецепт.** Состояние игры — структура; один ход — функция. Сначала доведите до конца на примере из условия.

**У автора.**
<!-- AUTO:algos:game_sim -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



---

## Коллекции и последовательности

<a id="alg-sort"></a>
### Сортировка и выбор лучшего

**Сигналы.** Порядок элементов — ключ к ответу: «самый частый», «первый по алфавиту», ранжирование.

**Рецепт.** `sort_by_key` с кортежем-ключом для сложного порядка. Если нужен только максимум по ключу, сортировка избыточна — `max_by_key`.

**Подводные камни.** `Iterator::max_by_key` при равных ключах возвращает последний элемент, а не первый.
`dedup` убирает только подряд идущие повторы — перед ним нужно отсортировать.

<!-- AUTO:code:seq::max_by_key -->
```rust
/// Элемент с наибольшим ключом; при равных ключах — первый встреченный
/// (в отличие от `Iterator::max_by_key`, который возвращает последний).
pub fn max_by_key<T: Clone, K: Ord, F: Fn(&T) -> K>(xs: &[T], key: F) -> Option<T> {
    let mut best: Option<(&T, K)> = None;
    for x in xs {
        let k = key(x);
        if best.as_ref().is_none_or(|(_, bk)| k > *bk) {
            best = Some((x, k));
        }
    }
    best.map(|(x, _)| x.clone())
}
```
<!-- /AUTO -->



<!-- AUTO:code:seq::dedup_sorted -->
```rust
/// Убирает подряд идущие дубликаты (для этого список должен быть отсортирован).
pub fn dedup_sorted<T: PartialEq + Clone>(xs: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    for x in xs {
        if out.last() != Some(x) {
            out.push(x.clone());
        }
    }
    out
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:sort -->
- 2020/10 Adapter Array ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_10.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_10.c)) — Разности отсортированных адаптеров бывают только 1 и 3; серия из k подряд идущих разностей 1 даёт 1,1,2,4,7 вариантов (…
- 2020/16 Ticket Translation ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_16.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_16.c)) — Для каждого поля строится маска допустимых позиций по всем валидным билетам; затем исключение: поле с единственным бито…
- 2021/08 Seven Segment Search ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_08.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_08.c)) — Представить шаблон как множество сегментов (или битовую маску): длина + мощность пересечения с 1 и 4 однозначно определ…
- 2022/13 Distress Signal ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_13.py)) — Сравнение удобно делать итеративно со стеком пар (prepend), а для части 2 можно не сортировать, а посчитать число пакет…
- 2023/05 If You Give A Seed A Fertilizer ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_05.py)) — Каждая карта — кусочно-постоянный сдвиг, поэтому интервал достаточно разрезать по границам диапазонов источника и сдвин…
- 2025/09 Movie Theater ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day09/src/part2.rs)) — Границы полигона достаточно проверять как n «тощих» прямоугольников между соседними точками контура; перебор по убывани…
- 2018/04 Repose Record ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day04/src/lib.rs) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_04.cpp)) — Строки приходят перемешанными — сортировка по таймстампу делает события последовательными, дальше линейный FSM-проход;…
- 2021/09 Smoke Basin ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_09.py)) — Локальный минимум ищется векторно через df - df.shift по 4 направлениям; бассейны — компоненты связности, ограниченные…
- 2021/10 Syntax Scoring ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_10.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_10.c)) — Обе части получаются из одного прохода со стеком: ошибка — первая несовпавшая закрывающая, автодополнение — оставшийся…
- 2023/04 Scratchcards ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_04.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2023/day04/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2023/aoc_2023_04.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_04.cpp)) — Копии не нужно материализовать: достаточно счётчика копий на карточку и одного прямого прохода, распространяющего счётч…
- 2023/07 Camel Cards ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_07.py)) — Сила руки — отсортированный по убыванию вектор частот; один sorted() с ключом [частоты, силы карт по порядку] даёт полн…
- 2024/05 Print Queue ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_05.cpp)) — Число последователей значения внутри update — готовый ранг позиции; сортировка (или placement) по нему даёт топологичес…
- 2015/02 I Was Told There Would Be No Math ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_02.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day02/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_02.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_02.cpp)) — Наименьшая грань и наименьший периметр определяются двумя наименьшими сторонами — достаточно один раз отсортировать тро…
- 2016/04 Security Through Obscurity ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_04.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day04/src/part1.rs)) — Checksum — это сортировка букв по ключу (-частота, буква); шифр — простой Caesar shift по модулю 26.
- 2020/05 Binary Boarding ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_05.cpp)) — Код места — двоичное число, B/R = 1; после сортировки пропуск ищется разностью множеств или сканированием соседей.
- …и ещё 3 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `sort`)
<!-- /AUTO -->



<a id="alg-count_freq"></a>
### Подсчёт частот

**Сигналы.** «Сколько раз встречается», самая частая и самая редкая буква, гамма- и эпсилон-бит.

**Рецепт.** `count_by` — словарь «элемент — число появлений». Для байтов и символов быстрее массив из 256 счётчиков.

<!-- AUTO:code:seq::count_by -->
```rust
/// Частоты элементов: «сколько раз встречается каждый».
pub fn count_by<T: Eq + Hash>(xs: &[T]) -> HashMap<&T, i64> {
    let mut m: HashMap<&T, i64> = HashMap::new();
    for x in xs {
        *m.entry(x).or_default() += 1;
    }
    m
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:count_freq -->
- 2025/11 Reactor ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day11/src/part2.rs)) — Путей астрономически много, но обязательные узлы (fft, dac) и узлы высокой степени делят граф на маленькие куски: доста…
- 2020/10 Adapter Array ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_10.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_10.c)) — Разности отсортированных адаптеров бывают только 1 и 3; серия из k подряд идущих разностей 1 даёт 1,1,2,4,7 вариантов (…
- 2015/05 Doesn't He Have Intern-Elves For This? ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_05.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day05/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_05.cpp)) — Непересекающаяся пара: достаточно помнить индекс первого вхождения каждой пары и сравнивать с index-1; 'xyx' — это прос…
- 2018/04 Repose Record ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day04/src/lib.rs) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_04.cpp)) — Строки приходят перемешанными — сортировка по таймстампу делает события последовательными, дальше линейный FSM-проход;…
- 2021/03 Binary Diagnostic ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2021/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2021/aoc_2021_03.cpp)) — Часть 1 — глобальный счётчик битов; часть 2 — поразрядное сужение множества кандидентов, критерий каждый раз считается…
- 2021/05 Hydrothermal Venture ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_05.c)) — Достаточно счётчика на точку (плотный 2D-массив или hash по Point); диагонали 45° отмечаются синхронным шагом по x и y.
- 2021/06 Lanternfish ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_06.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_06.c)) — Рыбы с одинаковым таймером неразличимы: храним счётчики по 9 возрастам, а не список рыб; сдвиг массива заменён вращение…
- 2021/14 Extended Polymerization ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_14.py)) — Строка растёт экспоненциально, но достаточно считать количество каждой пары букв: вставка C в AB переводит вес пары AB…
- 2023/07 Camel Cards ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_07.py)) — Сила руки — отсортированный по убыванию вектор частот; один sorted() с ключом [частоты, силы карт по порядку] даёт полн…
- 2024/05 Print Queue ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_05.cpp)) — Число последователей значения внутри update — готовый ранг позиции; сортировка (или placement) по нему даёт топологичес…
- 2024/14 Restroom Redoubt ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_14.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_14.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_14.cpp)) — Позиция после k шагов считается по модулю без пошаговой симуляции; для части 2 автор использует эвристику 'никакие два…
- 2015/01 Not Quite Lisp ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_01.cpp)) — Часть 2 — та же сумма с ранним выходом на первом отрицательном префиксе; вместо пересчёта срезов достаточно одной перем…
- 2016/04 Security Through Obscurity ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_04.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day04/src/part1.rs)) — Checksum — это сортировка букв по ключу (-частота, буква); шифр — простой Caesar shift по модулю 26.
- 2016/06 Signals and Noise ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_06.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day06/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_06.c)) — zip(*lines) даёт столбцы одной строкой; на столбец достаточно счётчика из 26 элементов и argmax/argmin.
- 2018/02 Inventory Management System ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2018/aoc_2018_02.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day02/src/main.rs) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_02.cpp)) — Строк мало (сотни), поэтому O(n^2) попарных сравнений дешевле, чем хэши по маскам; различие ровно в одной позиции означ…
- …и ещё 4 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `count_freq`)
<!-- /AUTO -->



<a id="alg-hash_set_lookup"></a>
### Множество: «уже видели»

**Сигналы.** Дедупликация, проверка принадлежности, отслеживание посещённых.

**Рецепт.** `HashSet` с `insert`, которое возвращает `false` для уже добавленных.
Для координат в пределах сетки быстрее булева матрица, для чисел до нескольких миллионов — `Vec<bool>`.

**У автора.**
<!-- AUTO:algos:hash_set_lookup -->
- 2021/08 Seven Segment Search ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_08.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_08.c)) — Представить шаблон как множество сегментов (или битовую маску): длина + мощность пересечения с 1 и 4 однозначно определ…
- 2015/07 Some Assembly Required ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_07.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day07/src/main.rs)) — Явная топологическая сортировка не нужна: очередь с возвратом неразрешённых инструкций в конец сходится не более чем за…
- 2019/03 Crossed Wires ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2019/aoc_2019_03.cpp)) — Проход по клеткам с запоминанием номера шага первого посещения решает обе части; минимум суммы шагов берётся только по…
- 2022/08 Treetop Tree House ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_08.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day08/src/main.rs)) — Видимость - бегущий максимум при обходе строки/столбца с каждого края; scenic score - число шагов до первого дерева не…
- 2022/09 Rope Bridge ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_09.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day09/src/lib.rs)) — Одно правило покрывает все случаи: если |dx| > 1 или |dy| > 1, хвост сдвигается на (sign(dx), sign(dy)); длина верёвки…
- 2022/12 Hill Climbing Algorithm ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_12.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_12.c)) — Часть 2 - просто multi-source BFS: положить в очередь все клетки 'a' (альтернатива - обратный BFS от E с обратным огран…
- 2023/04 Scratchcards ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_04.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2023/day04/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2023/aoc_2023_04.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_04.cpp)) — Копии не нужно материализовать: достаточно счётчика копий на карточку и одного прямого прохода, распространяющего счётч…
- 2024/05 Print Queue ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_05.cpp)) — Число последователей значения внутри update — готовый ранг позиции; сортировка (или placement) по нему даёт топологичес…
- 2024/08 Resonant Collinearity ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_08.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_08.cpp)) — Антиузлы — точки p1 + k*(p1-p2) на прямой через пару; часть 1 — k = +-1, часть 2 — все k, включая k = 0 (сами антенны).
- 2024/10 Hoof It ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_10.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_10.cpp)) — Высота строго растёт на 1, поэтому циклов нет и путь короче 9 шагов: часть 1 — достижимость (set), часть 2 — подсчёт пу…
- 2015/03 Perfectly Spheres in a Vacuum ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_03.cpp)) — Параметризация числом агентов (index % agents) превращает часть 2 в вызов той же функции; координаты не ограничены, поэ…
- 2016/01 No Time for a Taxicab ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day01/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2016/aoc_2016_01.cpp)) — Поворот на 90° — это ±1 по индексу в циклическом списке направлений; для поиска повторного посещения нужно шагать по кл…
- 2018/01 Chronal Calibration ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2018/aoc_2018_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_01.cpp)) — Сумма за период может быть отрицательной, поэтому повтор не обязательно встречается в первом проходе — нужно множество…
- 2020/01 Report Repair ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_01.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_01.cpp)) — Задача о сумме двух: вместо перебора пар достаточно проверить наличие дополнения 2020-n за O(1) через set или массив фл…
- 2020/05 Binary Boarding ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_05.cpp)) — Код места — двоичное число, B/R = 1; после сортировки пропуск ищется разностью множеств или сканированием соседей.
- …и ещё 3 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `hash_set_lookup`)
<!-- /AUTO -->



<a id="alg-prefix_sum"></a>
### Префиксные суммы

**Сигналы.** Много запросов суммы на отрезке; баланс уровня в скобках.

**Рецепт.** `p[k]` — сумма первых `k` элементов; сумма отрезка — `p[r] - p[l]`.

<!-- AUTO:code:seq::prefix_sums -->
```rust
/// Префиксные суммы: `p[k] = сумма xs[0..k]`. Сумма отрезка `[l, r)` равна `p[r] - p[l]`.
pub fn prefix_sums(xs: &[i64]) -> Vec<i64> {
    std::iter::once(0)
        .chain(xs.iter().scan(0, |acc, &x| {
            *acc += x;
            Some(*acc)
        }))
        .collect()
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:prefix_sum -->
- 2015/01 Not Quite Lisp ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_01.cpp)) — Часть 2 — та же сумма с ранним выходом на первом отрицательном префиксе; вместо пересчёта срезов достаточно одной перем…
<!-- /AUTO -->



<a id="alg-group_by"></a>
### Группировка

**Сигналы.** «Для каждого … своя запись»: ящики по идентификатору, кандидаты на поле, соседи вершины.

<!-- AUTO:code:seq::group_by -->
```rust
/// Группировка элементов по ключу.
pub fn group_by<T, K, F>(xs: &[T], key: F) -> HashMap<K, Vec<&T>>
where
    K: Eq + Hash,
    F: Fn(&T) -> K,
{
    let mut m: HashMap<K, Vec<&T>> = HashMap::new();
    for x in xs {
        m.entry(key(x)).or_default().push(x);
    }
    m
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:group_by -->
- 2024/12 Garden Groups ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_12.c)) — Регионы — компоненты связности одноцветных клеток (flood fill); периметр = число сторон клеток, у которых сосед другого…
- 2015/10 Elves Look, Elves Say ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_10.py)) — itertools.groupby — готовый run-length encoder, одна итерация — генераторное выражение; длина растёт примерно в 1.3 раз…
- 2019/06 Universal Orbit Map ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_06.c)) — Число прямых и непрямых орбит равно сумме глубин всех узлов, то есть сумме размеров поддеревьев; достаточно дерева дете…
- 2024/08 Resonant Collinearity ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_08.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_08.cpp)) — Антиузлы — точки p1 + k*(p1-p2) на прямой через пару; часть 1 — k = +-1, часть 2 — все k, включая k = 0 (сами антенны).
- 2016/03 Squares With Three Sides ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day03/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_03.c)) — Проверка треугольника — три сравнения сумм; часть 2 меняет только разбиение потока чисел на тройки (по столбцам, а не п…
- 2020/06 Custom Customs ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_06.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_06.c)) — Кто-либо ответил = объединение, все ответили = пересечение; в C буквы кодируются битами (1 << (c - 'a')) и пересечение…
- 2022/03 Rucksack Reorganization ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2022/aoc_2022_03.cpp)) — Общий элемент = пересечение множеств символов; приоритет = ord(c) - ord('a') + 1 (+26 для заглавных).
<!-- /AUTO -->



<a id="alg-zip_pairwise"></a>
### Соседние элементы

**Сигналы.** Сравнить с предыдущим, найти пару без общего элемента, расстояния между соседями.

**Рецепт.** `xs.windows(2)` — пары и окна; `a.iter().zip(b)` — две последовательности; `xs.iter().zip(xs.iter().skip(1))` — элемент и следующий за ним.

**У автора.**
<!-- AUTO:algos:zip_pairwise -->
- 2020/10 Adapter Array ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_10.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_10.c)) — Разности отсортированных адаптеров бывают только 1 и 3; серия из k подряд идущих разностей 1 даёт 1,1,2,4,7 вариантов (…
- 2022/13 Distress Signal ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_13.py)) — Сравнение удобно делать итеративно со стеком пар (prepend), а для части 2 можно не сортировать, а посчитать число пакет…
- 2023/05 If You Give A Seed A Fertilizer ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_05.py)) — Каждая карта — кусочно-постоянный сдвиг, поэтому интервал достаточно разрезать по границам диапазонов источника и сдвин…
- 2023/12 Hot Springs ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_12.py)) — Свободные точки распределяются по k+1 промежуткам между блоками (m лишних точек); для part 2 нужен memo/DP по (позиция,…
- 2025/09 Movie Theater ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day09/src/part2.rs)) — Границы полигона достаточно проверять как n «тощих» прямоугольников между соседними точками контура; перебор по убывани…
- 2015/05 Doesn't He Have Intern-Elves For This? ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_05.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day05/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_05.cpp)) — Непересекающаяся пара: достаточно помнить индекс первого вхождения каждой пары и сравнивать с index-1; 'xyx' — это прос…
- 2023/09 Mirage Maintenance ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_09.py)) — Следующее значение = сумма последних элементов всех строк разностей; предыдущее = свёртка первых элементов справа налев…
- 2023/13 Point of Incidence ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_13.py)) — Линия как множество (index, char): |symmetric_difference| == 0 — идеальное зеркало, == 2 — зеркало с одним испорченным…
- 2024/09 Disk Fragmenter ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_09.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_09.cpp)) — Диск хранится как список (файл, свободно)-промежутков, а не поблочно; часть 1 — deque с двух концов, часть 2 — проход с…
- 2016/06 Signals and Noise ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_06.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day06/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_06.c)) — zip(*lines) даёт столбцы одной строкой; на столбец достаточно счётчика из 26 элементов и argmax/argmin.
- 2017/01 Inverse Captcha ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2017/aoc_2017_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2017/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2017/aoc_2017_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2017/aoc_2017_01.cpp)) — Обе части — одна функция с параметром сдвига (1 и n/2); циклический сдвиг делается срезом строки, skip+chain или модуль…
- 2018/02 Inventory Management System ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2018/aoc_2018_02.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day02/src/main.rs) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_02.cpp)) — Строк мало (сотни), поэтому O(n^2) попарных сравнений дешевле, чем хэши по маскам; различие ровно в одной позиции означ…
- 2019/04 Secure Container ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_04.c)) — «Ровно два» означает существует серия равных цифр длины ровно 2; проверяется через минимальную длину серии среди всех с…
- 2020/05 Binary Boarding ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_05.cpp)) — Код места — двоичное число, B/R = 1; после сортировки пропуск ищется разностью множеств или сканированием соседей.
- 2021/01 Sonar Sweep ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2021/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2021/aoc_2021_01.cpp) [php](https://github.com/happycoder74/adventofcode/blob/e4c1e40/PHP/2021/01/aoc_2021_01.php)) — Сравнение сумм соседних окон длины k сводится к сравнению элементов на расстоянии k — общие k-1 элементов сокращаются.
- …и ещё 2 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `zip_pairwise`)
<!-- /AUTO -->



<a id="alg-reduce_accumulate"></a>
### Свёртка

**Сигналы.** Сумма, произведение, максимум, число элементов, удовлетворяющих условию — всё, что получается за один проход.

**Рецепт.** `sum`, `product`, `max`, `min`, `count`, `fold`; во второй части задачи ту же свёртку часто можно оставить, сменив только начальное состояние.

**У автора.**
<!-- AUTO:algos:reduce_accumulate -->
- 2025/12 Christmas Tree Farm ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day12/src/part1.rs)) — Нижняя оценка площади (каждый пакет занимает ровно 9 клеток, суммарно 9 * сумма количеств) — необходимое условие, котор…
- 2020/10 Adapter Array ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_10.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_10.c)) — Разности отсортированных адаптеров бывают только 1 и 3; серия из k подряд идущих разностей 1 даёт 1,1,2,4,7 вариантов (…
- 2020/16 Ticket Translation ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_16.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_16.c)) — Для каждого поля строится маска допустимых позиций по всем валидным билетам; затем исключение: поле с единственным бито…
- 2022/20 Grove Positioning System ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_20.py)) — Пары (число, индекс) нужны из-за дубликатов; перемещение элемента на k позиций по кругу - rotate/popleft/rotate/appendl…
- 2024/12 Garden Groups ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_12.c)) — Регионы — компоненты связности одноцветных клеток (flood fill); периметр = число сторон клеток, у которых сосед другого…
- 2015/06 Probably a Fire Hazard ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_06.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day06/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_06.c)) — Прямоугольник — это срез (numpy) или два вложенных цикла; для 1000 команд на сетке 1000×1000 наивного обновления клеток…
- 2015/08 Matchsticks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_08.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day08/src/main.rs)) — Строку не нужно реально декодировать/кодировать — достаточно посчитать разницу длин по правилам: escape-флаг + один про…
- 2015/09 All in a Single Night ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_09.py)) — Городов мало, поэтому полный перебор перестановок через itertools.permutations решает обе части (TSP-путь без возврата…
- 2016/07 Internet Protocol Version 7 ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_07.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_07.c)) — Разделить строку на два «канала» (supernet / hypernet); перекрывающиеся ABA ловятся lookahead (?=(...)) в Python и ручн…
- 2018/03 No Matter How You Slice It ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day03/src/main.rs) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_03.cpp)) — Одна сетка счётчиков решает обе части: перекрытия — клетки >= 2, искомый прямоугольник — все клетки равны 1.
- 2018/06 Chronal Coordinates ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day06/src/lib.rs)) — Область конечна, только если точка не получила ни одной граничной клетки прямоугольника — дополнительные проходы не нуж…
- 2020/09 Encoding Error ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_09.c)) — Окно фиксированной ширины проверяется перебором пар; для части 2 сумма диапазона ищется перебором с тройной вложенность…
- 2021/07 The Treachery of Whales ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_07.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_07.c)) — Автор перебирает все позиции; закрытая форма: для суммы |x-p| оптимум — медиана, для суммы треугольных чисел d(d+1)/2 —…
- 2022/07 No Space Left On Device ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_07.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day07/src/main.rs) [php](https://github.com/happycoder74/adventofcode/blob/e4c1e40/PHP/2022/07/aoc_2022_07.php)) — Дерево каталогов строить не нужно: dict с ключом-путём (tuple / Vec<&str>), а размер файла прибавляется всем префиксам…
- 2022/08 Treetop Tree House ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_08.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day08/src/main.rs)) — Видимость - бегущий максимум при обходе строки/столбца с каждого края; scenic score - число шагов до первого дерева не…
- …и ещё 24 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `reduce_accumulate`)
<!-- /AUTO -->



<a id="alg-stack_cancel"></a>
### Стек: отмена встречных пар

**Сигналы.** Соседние противоположности взаимно уничтожаются: скобки, строчная и заглавная буквы, реагенты.

**Рецепт.** Идите по элементам и кладите в стек; если верх стека — противоположность текущему, уберите верх.

**Подводные камни.** Каскадные отмены обрабатывать отдельно не нужно: стек раскручивается сам.

<!-- AUTO:code:seq::cancel_pairs -->
```rust
/// Взаимное уничтожение соседних пар «строчная — заглавная буква» одним проходом по стеку.
/// Каскадные отмены обрабатывать отдельно не нужно: стек «раскручивается» сам.
pub fn cancel_pairs(s: &str) -> String {
    let mut stack: Vec<char> = Vec::new();
    for c in s.chars() {
        match stack.last() {
            Some(&top) if top != c && top.eq_ignore_ascii_case(&c) => {
                stack.pop();
            }
            _ => stack.push(c),
        }
    }
    stack.into_iter().collect()
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:stack_cancel -->
- 2018/05 Alchemical Reduction ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day05/src/lib.rs)) — Реагирующая пара — одна буква в разных регистрах: (a ^ b) == 0x20; стек обрабатывает каскадные реакции (abBA) за один п…
<!-- /AUTO -->



<a id="alg-linked_list_sim"></a>
### Список на индексах

**Сигналы.** Тысячи вставок и удалений в середине списка; перемешивание по ключам; игра по кругу.

**Рецепт.** `IndexList` — двусвязный список на двух массивах, любая перестановка за O(1), без `Rc<RefCell<…>>`.
Вариант `ring` замыкает список в кольцо.

<!-- AUTO:code:seq::IndexList -->
```rust
/// Двусвязный список на индексах: вставка, удаление и переход к соседу за O(1) —
/// без `Rc<RefCell<…>>`. Классика для «перемешать список по ключам» и игр по кругу.
/// Элементы списка — числа `0..n`; фиктивный узел замыкает список.
#[derive(Clone, Debug)]
pub struct IndexList {
    next: Vec<usize>,
    prev: Vec<usize>,
    linked: Vec<bool>,
    len: usize,
    circular: bool,
    head: Option<usize>,
}

impl IndexList {
    /// Линейный список из элементов `0..n` по порядку.
    pub fn from_len(n: usize) -> Self {
        let d = n; // индекс фиктивного узла
        let mut next = Vec::with_capacity(n + 1);
        let mut prev = Vec::with_capacity(n + 1);
        for i in 0..n {
            next.push(i + 1);
            prev.push(if i == 0 { d } else { i - 1 });
        }
        next.push(if n == 0 { d } else { 0 });
        prev.push(if n == 0 { d } else { n - 1 });
        Self {
            next,
            prev,
            linked: vec![true; n],
            len: n,
            circular: false,
            head: (n > 0).then_some(0),
        }
    }

    /// Кольцо из элементов `0..n`: после последнего идёт первый.
    pub fn ring(n: usize) -> Self {
        let mut list = Self::from_len(n);
        list.circular = true;
        if n > 0 {
            list.next[n - 1] = 0;
            list.prev[0] = n - 1;
        }
        list
    }

    fn dummy(&self) -> usize {
        self.next.len() - 1
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn is_linked(&self, item: usize) -> bool {
        self.linked[item]
    }

    /// Первый элемент или `None`.
    pub fn first(&self) -> Option<usize> {
        if self.circular {
            self.head
        } else {
            let d = self.dummy();
            (self.next[d] != d).then_some(self.next[d])
        }
    }

    /// Элемент после `item` (в кольце после последнего — первый).
    pub fn next_of(&self, item: usize) -> usize {
        self.next[item]
    }

    fn unlink(&mut self, item: usize) {
        let (p, n) = (self.prev[item], self.next[item]);
        self.next[p] = n;
        self.prev[n] = p;
        self.linked[item] = false;
        self.len -= 1;
        if self.circular && self.head == Some(item) {
            self.head = if self.len == 0 { None } else { Some(n) };
        }
    }

    fn link_after(&mut self, pos: usize, item: usize) {
        let n = self.next[pos];
        self.next[pos] = item;
        self.prev[item] = pos;
        self.next[item] = n;
        self.prev[n] = item;
        self.linked[item] = true;
        self.len += 1;
    }

    /// Исключить `item` из списка (сам элемент остаётся доступным для вставки).
    pub fn remove(&mut self, item: usize) {
        assert!(self.is_linked(item));
        self.unlink(item);
    }

    /// Вставить исключённый `item` сразу после `pos` (в кольце `pos == item` до удаления
    /// означает «не двигать»).
    pub fn insert_after(&mut self, pos: usize, item: usize) {
        assert!(!self.is_linked(item) && self.is_linked(pos));
        self.link_after(pos, item);
    }

    /// Переставить `item` сразу после `pos`; оба уже в списке.
    pub fn move_after(&mut self, item: usize, pos: usize) {
        assert!(self.is_linked(item) && self.is_linked(pos));
        if item == pos {
            return;
        }
        self.unlink(item);
        self.link_after(pos, item);
    }

    /// Обход от первого до последнего элемента.
    pub fn iter(&self) -> impl Iterator<Item = usize> + '_ {
        let d = self.dummy();
        let mut cur = if self.circular {
            self.head.unwrap_or(d)
        } else {
            self.next[d]
        };
        let mut left = self.len;
        std::iter::from_fn(move || {
            if left == 0 || cur == d {
                None
            } else {
                left -= 1;
                let item = cur;
                cur = self.next[cur];
                Some(item)
            }
        })
    }

    /// `count` шагов по кольцу, начиная с `start` (он включён).
    pub fn around(&self, start: usize, count: usize) -> impl Iterator<Item = usize> + '_ {
        assert!(
            self.circular,
            "around: поддерживается только для кольца IndexList::ring"
        );
        assert!(
            count == 0 || self.is_linked(start),
            "around: стартовый элемент не в списке"
        );
        let mut cur = Some(start);
        let mut left = count;
        std::iter::from_fn(move || {
            if left == 0 {
                return None;
            }
            left -= 1;
            let item = cur?;
            cur = Some(self.next[item]);
            Some(item)
        })
    }
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:linked_list_sim -->
- 2021/18 Snailfish ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_18.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_18.c)) — Вместо двоичного дерева — плоский список листьев с глубиной: explode/split — локальные операции вставки/удаления над со…
- 2022/20 Grove Positioning System ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_20.py)) — Пары (число, индекс) нужны из-за дубликатов; перемещение элемента на k позиций по кругу - rotate/popleft/rotate/appendl…
- 2024/09 Disk Fragmenter ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_09.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_09.cpp)) — Диск хранится как список (файл, свободно)-промежутков, а не поблочно; часть 1 — deque с двух концов, часть 2 — проход с…
<!-- /AUTO -->



<a id="alg-heap_priority_queue"></a>
### Куча

**Сигналы.** Постоянно нужен минимальный (или максимальный) элемент при добавлении новых.

**Рецепт.** `BinaryHeap` — куча с максимумом; для минимума оборачивайте в `Reverse`. Основной потребитель — Дейкстра.

**У автора.**
<!-- AUTO:algos:heap_priority_queue -->
- 2025/08 Playground ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day08/src/part1.rs)) — Ближайшие 1000 связей — обрезанная кластеризация в духе Краскала: сортировка пар по расстоянию через BinaryHeap с перев…
<!-- /AUTO -->



<a id="alg-interval_merge_split"></a>
### Интервалы: слияние, вычитание, покрытие

**Сигналы.** Диапазоны пересекаются, их нужно резать и объединять; «какая длина покрыта», «сколько интервалов накладываются».

**Рецепт.** Полуоткрытые интервалы `[lo, hi)`: стык двух частей не требует поправок на единицу.
`merge` сливает пересекающиеся, `subtract_all` вычитает набор, `max_overlap` считает максимальное наложение.

**Подводные камни.** Сортировка перед слиянием обязательна. У замкнутых интервалов `[a, b]` стык `b` и `b + 1` — разные ситуации, решайте заранее, какая нужна.

<!-- AUTO:code:interval::Interval -->
```rust
/// Полуоткрытый интервал `[lo, hi)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub lo: i64,
    pub hi: i64,
}

impl Interval {
    pub fn new(lo: i64, hi: i64) -> Self {
        Self { lo, hi }
    }

    pub fn len(&self) -> i64 {
        let diff = i128::from(self.hi) - i128::from(self.lo);
        if diff <= 0 {
            0
        } else {
            i64::try_from(diff).expect("Interval::len: длина не помещается в i64")
        }
    }

    pub fn is_empty(&self) -> bool {
        self.hi <= self.lo
    }
}
```
<!-- /AUTO -->



<!-- AUTO:code:interval::merge -->
```rust
/// Слияние пересекающихся и соприкасающихся интервалов; результат отсортирован.
pub fn merge(mut ivs: Vec<Interval>) -> Vec<Interval> {
    ivs.retain(|iv| !iv.is_empty());
    ivs.sort_by_key(|i| (i.lo, i.hi));
    let mut out: Vec<Interval> = Vec::new();
    for iv in ivs {
        match out.last_mut() {
            Some(last) if iv.lo <= last.hi => last.hi = last.hi.max(iv.hi),
            _ => out.push(iv),
        }
    }
    out
}
```
<!-- /AUTO -->



<!-- AUTO:code:interval::subtract -->
```rust
/// Вычитание `b` из `a`: от нуля до двух кусков.
pub fn subtract(a: Interval, b: Interval) -> Vec<Interval> {
    if a.is_empty() {
        return Vec::new();
    }
    if b.is_empty() || b.hi <= a.lo || b.lo >= a.hi {
        return vec![a];
    }
    let mut out = Vec::new();
    if a.lo < b.lo {
        out.push(Interval::new(a.lo, b.lo));
    }
    if b.hi < a.hi {
        out.push(Interval::new(b.hi, a.hi));
    }
    out
}
```
<!-- /AUTO -->

<!-- AUTO:code:interval::subtract_all -->
```rust
/// Вычитание набора интервалов из набора интервалов (результат отсортирован, без пересечений).
pub fn subtract_all(from: &[Interval], what: &[Interval]) -> Vec<Interval> {
    let mut cur = merge(from.to_vec());
    for &b in what {
        cur = merge(cur.into_iter().flat_map(|a| subtract(a, b)).collect());
    }
    cur
}
```
<!-- /AUTO -->



<!-- AUTO:code:interval::max_overlap -->
```rust
/// Максимальное число интервалов, покрывающих одну точку (сканирующая прямая).
pub fn max_overlap(ivs: &[Interval]) -> i64 {
    let mut events: Vec<(i64, i64)> = ivs
        .iter()
        .filter(|i| !i.is_empty())
        .flat_map(|i| [(i.lo, 1), (i.hi, -1)])
        .collect();
    events.sort(); // в одной точке сначала закрываются (−1), потом открываются (+1)
    let (mut cur, mut best) = (0, 0);
    for (_, d) in events {
        cur += d;
        best = best.max(cur);
    }
    best
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:interval_merge_split -->
- 2023/05 If You Give A Seed A Fertilizer ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_05.py)) — Каждая карта — кусочно-постоянный сдвиг, поэтому интервал достаточно разрезать по границам диапазонов источника и сдвин…
- 2025/05 Cafeteria ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day05/src/part2.rs)) — Площадь объединения диапазонов = сумма длин после того, как из каждого нового диапазона вычтены все ранее принятые; ост…
<!-- /AUTO -->



<a id="alg-sparse_compression"></a>
### Сжатое представление

**Сигналы.** Координаты очень большие, а занятых точек мало: трёхмерные и четырёхмерные «карманы».

**Рецепт.** Храните только занятые точки — словарь или множество с ключом-кортежем. Пустые клетки не существуют.

**У автора.**
<!-- AUTO:algos:sparse_compression -->
- 2024/09 Disk Fragmenter ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_09.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_09.cpp)) — Диск хранится как список (файл, свободно)-промежутков, а не поблочно; часть 1 — deque с двух концов, часть 2 — проход с…
<!-- /AUTO -->



<a id="alg-precompute_lookup"></a>
### Предвычисления

**Сигналы.** Одна и та же величина считается многократно; малая область значений.

**Рецепт.** Посчитайте всё один раз в таблицу и берите готовое. Стоимость подготовки окупается при повторном использовании.

**У автора.**
<!-- AUTO:algos:precompute_lookup -->
- 2020/10 Adapter Array ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_10.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_10.c)) — Разности отсортированных адаптеров бывают только 1 и 3; серия из k подряд идущих разностей 1 даёт 1,1,2,4,7 вариантов (…
- 2022/07 No Space Left On Device ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_07.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day07/src/main.rs) [php](https://github.com/happycoder74/adventofcode/blob/e4c1e40/PHP/2022/07/aoc_2022_07.php)) — Дерево каталогов строить не нужно: dict с ключом-путём (tuple / Vec<&str>), а размер файла прибавляется всем префиксам…
- 2023/11 Cosmic Expansion ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_11.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_11.cpp)) — Не расширять сетку: хранить индексы пустых линий и добавлять (multiplier-1) за каждую пустую линию на отрезке между пар…
- 2025/02 Gift Shop ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day02/src/part2.rs)) — Число из k повторений m-значного блока делится на 1 + 10^m + 10^(2m) + … + 10^((k-1)m): повтор проверяется остатком от…
- 2022/02 Rock Paper Scissors ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_02.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day02/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_02.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2022/aoc_2022_02.cpp)) — Обе части - таблицы 3x3: очки исхода и обратная таблица 'исход -> фигура'; индексы получаются вычитанием 'A'/'X' из бук…
- 2024/04 Ceres Search ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2024/src/aoc_2024_04.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_04.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_04.cpp)) — Часть 2 ищется по центральной 'A' и 4 поворотам пары диагоналей; коды 'M' и 'S' отличаются на 6, поэтому достаточно abs…
<!-- /AUTO -->



<a id="alg-symmetry_reduction"></a>
### Симметрия

**Сигналы.** Зеркала, повороты на 90°, одинаковые строки и столбцы.

**Рецепт.** Считайте одну часть, остальное получайте отражением. Для поиска зеркал сравнивайте готовые строки и столбцы как целое.

**У автора.**
<!-- AUTO:algos:symmetry_reduction -->
- 2023/13 Point of Incidence ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_13.py)) — Линия как множество (index, char): |symmetric_difference| == 0 — идеальное зеркало, == 2 — зеркало с одним испорченным…
<!-- /AUTO -->



<a id="alg-permutation_enum"></a>
### Перестановки и сочетания

**Сигналы.** Порядок элементов влияет на результат и элементов не более десяти; выбрать `k` из `n`.

**Подводные камни.** Факториал: 10 элементов — 3,6 миллиона перестановок, 13 — уже шесть миллиардов.

<!-- AUTO:code:search::permutations -->
```rust
/// Все перестановки `items` (алгоритм Хипа).
pub fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    let mut a = items.to_vec();
    let n = a.len();
    let mut c = vec![0usize; n];
    let mut out = vec![a.clone()];
    let mut i = 0;
    while i < n {
        if c[i] < i {
            a.swap(if i % 2 == 0 { 0 } else { c[i] }, i);
            out.push(a.clone());
            c[i] += 1;
            i = 0;
        } else {
            c[i] = 0;
            i += 1;
        }
    }
    out
}
```
<!-- /AUTO -->



<!-- AUTO:code:search::combinations -->
```rust
/// Все `k`-элементные сочетания из `items` (порядок элементов сохраняется).
pub fn combinations<T: Clone>(items: &[T], k: usize) -> Vec<Vec<T>> {
    let n = items.len();
    let mut out = Vec::new();
    if k > n {
        return out;
    }
    let mut idx: Vec<usize> = (0..k).collect();
    loop {
        out.push(idx.iter().map(|&i| items[i].clone()).collect());
        // следующее сочетание: крайний индекс, который ещё можно увеличить
        let mut pos = k;
        while pos > 0 && idx[pos - 1] == n - k + pos - 1 {
            pos -= 1;
        }
        if pos == 0 {
            break;
        }
        idx[pos - 1] += 1;
        for j in pos..k {
            idx[j] = idx[j - 1] + 1;
        }
    }
    out
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:permutation_enum -->
- 2021/18 Snailfish ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_18.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_18.c)) — Вместо двоичного дерева — плоский список листьев с глубиной: explode/split — локальные операции вставки/удаления над со…
- 2015/09 All in a Single Night ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_09.py)) — Городов мало, поэтому полный перебор перестановок через itertools.permutations решает обе части (TSP-путь без возврата…
- 2024/08 Resonant Collinearity ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_08.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_08.cpp)) — Антиузлы — точки p1 + k*(p1-p2) на прямой через пару; часть 1 — k = +-1, часть 2 — все k, включая k = 0 (сами антенны).
- 2017/02 Corruption Checksum ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2017/aoc_2017_02.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2017/day02/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2017/aoc_2017_02.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2017/aoc_2017_02.cpp)) — В каждой строке ровно одна пара делится нацело, а k мало — достаточно перебрать все пары.
<!-- /AUTO -->



---

## Биты и кодирование

<a id="alg-bit_ops"></a>
### Битовые операции

**Сигналы.** Маски, флаги, исключающее «или», сдвиги, «установленные биты числа».

**Рецепт.** `x & (1 << i)`, `x ^ y`, `x >> k`, `x.count_ones()`. Номера установленных битов — `bits_set`.

<!-- AUTO:code:search::bits_set -->
```rust
/// Номера установленных битов маски, от младших к старшим.
pub fn bits_set(mut mask: u64) -> Vec<u32> {
    let mut out = Vec::new();
    while mask != 0 {
        out.push(mask.trailing_zeros());
        mask &= mask - 1; // сбрасываем младший установленный бит
    }
    out
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:bit_ops -->
- 2025/10 Factory ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day10/src/part2.rs)) — Кнопки — векторы над целыми числами: для каждой лампы сумма нажатий содержащих её кнопок должна равняться joltage; это…
- 2020/14 Docking Data ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_14.c)) — Маска — 36 бит; в части 2 каждый X удваивает число адресов (2^X адресов), а память адрес -> значение держится в хэш-таб…
- 2020/16 Ticket Translation ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_16.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_16.c)) — Для каждого поля строится маска допустимых позиций по всем валидным билетам; затем исключение: поле с единственным бито…
- 2021/08 Seven Segment Search ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_08.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_08.c)) — Представить шаблон как множество сегментов (или битовую маску): длина + мощность пересечения с 1 и 4 однозначно определ…
- 2015/07 Some Assembly Required ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_07.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day07/src/main.rs)) — Явная топологическая сортировка не нужна: очередь с возвратом неразрешённых инструкций в конец сходится не более чем за…
- 2018/05 Alchemical Reduction ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day05/src/lib.rs)) — Реагирующая пара — одна буква в разных регистрах: (a ^ b) == 0x20; стек обрабатывает каскадные реакции (abBA) за один п…
- 2021/03 Binary Diagnostic ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2021/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2021/aoc_2021_03.cpp)) — Часть 1 — глобальный счётчик битов; часть 2 — поразрядное сужение множества кандидентов, критерий каждый раз считается…
- 2020/06 Custom Customs ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_06.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_06.c)) — Кто-либо ответил = объединение, все ответили = пересечение; в C буквы кодируются битами (1 << (c - 'a')) и пересечение…
<!-- /AUTO -->



<a id="alg-bitmask_enum"></a>
### Перебор подмножеств по маске

**Сигналы.** Перебрать все подмножества небольшого множества или все подмножества данного множества.

<!-- AUTO:code:search::subsets_of -->
```rust
/// Все подмножества битовой маски `mask` (включая пустое и само `mask`), от большого к малому.
pub fn subsets_of(mask: u32) -> impl Iterator<Item = u32> {
    let mut sub = mask;
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let cur = sub;
        if sub == 0 {
            done = true;
        } else {
            sub = (sub - 1) & mask;
        }
        Some(cur)
    })
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:bitmask_enum -->
- 2020/14 Docking Data ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_14.c)) — Маска — 36 бит; в части 2 каждый X удваивает число адресов (2^X адресов), а память адрес -> значение держится в хэш-таб…
<!-- /AUTO -->



<a id="alg-custom_hash"></a>
### Свой хэш

**Сигналы.** Нужно реализовать выдуманную хэш-функцию или найти вход с заданным префиксом хэша.

**Рецепт.** Стандартные хэши берите из крейтов (`md-5` для MD5), выдуманные — реализуйте по описанию. Перебор входов с заданным префиксом оптимизируется сравнением байтов, а не шестнадцатеричной строки.

**У автора.**
<!-- AUTO:algos:custom_hash -->
- 2016/05 How About a Nice Game of Chess? ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_05.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day05/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_05.c)) — Условие зависит только от префикса хэша; собственный MD5 в C проверяет первые байты дайджеста (buf[0]==0 && buf[1]==0 &…
- 2015/04 The Ideal Stocking Stuffer ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_04.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day04/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_04.c)) — Проверять сырые байты digest вместо hex-строки и хэшировать префикс ключа один раз (Rust: clone() готового md5::Context…
<!-- /AUTO -->



<a id="alg-encoding"></a>
### Системы счисления

**Сигналы.** Числа в необычной системе: с цифрами `-2..2`, с буквами вместо цифр; маски битов.

**Рецепт.** `to_digits` и `from_digits` — для обычного случая с неотрицательными цифрами; для цифр с отрицательными значениями добавьте перенос в обе стороны.

**Подводные камни.** В несимметричных системах остаток от деления на отрицательное основание требует приведения к диапазону цифр.

<!-- AUTO:code:math::to_digits -->
```rust
/// Цифры числа в системе счисления `base`, от старших к младшим (для 0 — `[0]`).
pub fn to_digits(n: i64, base: i64) -> Vec<i64> {
    assert!(base >= 2, "to_digits: основание должно быть >= 2");
    let b = base as u64;
    let mut n = n.unsigned_abs();
    let mut out = vec![(n % b) as i64];
    n /= b;
    while n != 0 {
        out.push((n % b) as i64);
        n /= b;
    }
    out.reverse();
    out
}
```
<!-- /AUTO -->



<!-- AUTO:code:math::from_digits -->
```rust
/// Число по цифрам в системе счисления `base` (обратно к `to_digits`).
pub fn from_digits(digits: &[i64], base: i64) -> i64 {
    digits.iter().fold(0, |acc, &d| acc * base + d)
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:encoding -->
- 2021/16 Packet Decoder ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_16.py)) — Битовый поток удобно держать строкой и возвращать остаток из рекурсии; для оператора с 15-битной длиной подпакеты читаю…
- 2021/03 Binary Diagnostic ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2021/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2021/aoc_2021_03.cpp)) — Часть 1 — глобальный счётчик битов; часть 2 — поразрядное сужение множества кандидентов, критерий каждый раз считается…
- 2022/25 Full of Hot Air ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_25.py)) — Сбалансированная base-5: остаток > 2 заменяется на остаток-5 с переносом +1; компактный трюк - if n > 2: n += 2 перед n…
- 2020/05 Binary Boarding ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_05.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_05.cpp)) — Код места — двоичное число, B/R = 1; после сортировки пропуск ищется разностью множеств или сканированием соседей.
<!-- /AUTO -->



---

## Геометрия и сетки

Соглашение шаблонов: `(x, y)` — столбец и строка, `y` растёт вниз, как в тексте ввода. Координаты знаковые,
чтобы сосед за краем не переполнялся, а граница проверялась одним вызовом.

<a id="alg-grid_walk"></a>
### Ходьба по сетке с направлениями

**Сигналы.** Позиция и направление; команды «вперёд», «вправо», «влево».

**Рецепт.** Направление — пара смещений; поворот на 90° — `turn`. Соседи в пределах сетки — `neighbors4`, `neighbors8`.

<!-- AUTO:code:grid::turn -->
```rust
/// Поворот направления на 90°. `right = true` — по часовой стрелке на экране (y растёт вниз).
pub fn turn(d: (i64, i64), right: bool) -> (i64, i64) {
    if right { (-d.1, d.0) } else { (d.1, -d.0) }
}
```
<!-- /AUTO -->



<!-- AUTO:code:grid::neighbors4 -->
```rust
/// Соседи `(x, y)` внутри сетки: 4-связные.
pub fn neighbors4(g: &Grid, p: (i64, i64)) -> impl Iterator<Item = (i64, i64)> {
    DIRS4
        .iter()
        .filter_map(move |&(dx, dy)| Some((p.0.checked_add(dx)?, p.1.checked_add(dy)?)))
        .filter(|&(x, y)| g.in_bounds(x, y))
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:grid_walk -->
- 2023/10 Pipe Maze ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_10.py)) — Идя по циклу с направлением, клетки слева и справа от сегмента всегда принадлежат одной и той же области (внутренней ил…
- 2024/15 Warehouse Woes ([cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_15.cpp)) — Часть 1: цепочку не нужно двигать целиком — достаточно найти свободную клетку за ней и протащить swap-ами; часть 2 треб…
- 2017/03 Spiral Memory ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2017/aoc_2017_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2017/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2017/aoc_2017_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2017/aoc_2017_03.cpp)) — Формула не нужна: правило поворота по знакам и модулям x, y даёт координаты шаг за шагом, а словарь координата -> значе…
- 2019/03 Crossed Wires ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2019/aoc_2019_03.cpp)) — Проход по клеткам с запоминанием номера шага первого посещения решает обе части; минимум суммы шагов берётся только по…
- 2020/12 Rain Risk ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_12.c)) — Поворот на 90° — это перестановка (dx,dy) -> (-dy,dx); во второй части все команды, кроме F, двигают waypoint, а F двиг…
- 2022/09 Rope Bridge ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_09.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day09/src/lib.rs)) — Одно правило покрывает все случаи: если |dx| > 1 или |dy| > 1, хвост сдвигается на (sign(dx), sign(dy)); длина верёвки…
- 2022/14 Regolith Reservoir ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_14.py)) — defaultdict(lambda: '.') - бесконечная сетка; пол в части 2 моделируется условием 'y == max_y + 1 -> остановиться'; час…
- 2023/03 Gear Ratios ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2023/aoc_2023_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_03.cpp)) — Число и символ соседствуют <=> среди 8 соседей любой цифры числа есть символ; для шестерён идти от '*', а клетки уже пр…
- 2023/11 Cosmic Expansion ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_11.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_11.cpp)) — Не расширять сетку: хранить индексы пустых линий и добавлять (multiplier-1) за каждую пустую линию на отрезке между пар…
- 2024/06 Guard Gallivant ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_06.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_06.cpp)) — Препятствие имеет смысл ставить только на клетках пути из части 1; зацикливание — повтор пары (позиция, направление), а…
- 2024/10 Hoof It ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_10.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_10.cpp)) — Высота строго растёт на 1, поэтому циклов нет и путь короче 9 шагов: часть 1 — достижимость (set), часть 2 — подсчёт пу…
- 2015/03 Perfectly Spheres in a Vacuum ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2015/aoc_2015_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2015/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2015/aoc_2015_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2015/aoc_2015_03.cpp)) — Параметризация числом агентов (index % agents) превращает часть 2 в вызов той же функции; координаты не ограничены, поэ…
- 2016/01 No Time for a Taxicab ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day01/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2016/aoc_2016_01.cpp)) — Поворот на 90° — это ±1 по индексу в циклическом списке направлений; для поиска повторного посещения нужно шагать по кл…
- 2016/02 Bathroom Security ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_02.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day02/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_02.c)) — Пустые клетки нестандартной клавиатуры закодировать sentinel-ом ('0' / 'X') в полной прямоугольной матрице — тогда пров…
- 2020/03 Toboggan Trajectory ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_03.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_03.cpp)) — Горизонтальный перенос — это модуль: col = (col + dx) % width; достаточно пройти по строкам с шагом dy.
- …и ещё 1 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `grid_walk`)
<!-- /AUTO -->



<a id="alg-grid_traverse"></a>
### Обход сетки и работа со столбцами

**Сигналы.** «В каждом столбце», «по вертикали», одна и та же логика для строк и столбцов.

**Рецепт.** `transpose_lines` превращает столбцы в строки — дальше обрабатывайте как строки.

<!-- AUTO:code:grid::transpose -->
```rust
/// Транспонирование матрицы (строки становятся столбцами).
pub fn transpose<T: Clone>(m: &[Vec<T>]) -> Vec<Vec<T>> {
    let h = m.len();
    let w = m.first().map_or(0, Vec::len);
    (0..w)
        .map(|x| (0..h).map(|y| m[y][x].clone()).collect())
        .collect()
}
```
<!-- /AUTO -->

<!-- AUTO:code:grid::transpose_lines -->
```rust
/// Транспонирование текстовых строк: удобно обрабатывать ввод по столбцам.
pub fn transpose_lines(lines: &[&str]) -> Vec<String> {
    let rows: Vec<Vec<char>> = lines.iter().map(|l| l.chars().collect()).collect();
    transpose(&rows)
        .into_iter()
        .map(|col| col.into_iter().collect())
        .collect()
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:grid_traverse -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-direction_vectors"></a>
### Векторы направлений и сетка

**Сигналы.** Соседние клетки, 4-связность или 8-связность, обход всех клеток.

**Рецепт.** Тип `Grid` хранит символы, `get` за краем возвращает значение по умолчанию, `find_all` находит все позиции символа.

<!-- AUTO:code:grid::DIRS4 -->
```rust
/// 4-связные смещения: вверх, вниз, влево, вправо.
pub const DIRS4: [(i64, i64); 4] = [(0, -1), (0, 1), (-1, 0), (1, 0)];
```
<!-- /AUTO -->



<!-- AUTO:code:grid::DIRS8 -->
```rust
/// 8-связные смещения: стороны и диагонали.
pub const DIRS8: [(i64, i64); 8] = [
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
];
```
<!-- /AUTO -->



<!-- AUTO:code:grid::Grid -->
```rust
/// Прямоугольная сетка символов.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    pub w: usize,
    pub h: usize,
    cells: Vec<char>,
}

impl Grid {
    /// Строит сетку из строк; короткие строки дополняются пробелами.
    pub fn new(lines: &[&str]) -> Self {
        let h = lines.len();
        let w = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        let mut cells = vec![' '; w * h];
        for (y, line) in lines.iter().enumerate() {
            for (x, c) in line.chars().enumerate() {
                cells[y * w + x] = c;
            }
        }
        Self { w, h, cells }
    }

    pub fn in_bounds(&self, x: i64, y: i64) -> bool {
        usize::try_from(x).is_ok_and(|ux| ux < self.w)
            && usize::try_from(y).is_ok_and(|uy| uy < self.h)
    }

    fn index(&self, x: i64, y: i64) -> usize {
        y as usize * self.w + x as usize
    }

    /// Клетка; за пределами сетки — `default` (освобождает от проверок границ).
    pub fn get(&self, x: i64, y: i64, default: char) -> char {
        if self.in_bounds(x, y) {
            self.cells[self.index(x, y)]
        } else {
            default
        }
    }

    pub fn set(&mut self, x: i64, y: i64, c: char) {
        assert!(self.in_bounds(x, y), "set за пределами сетки: ({x}, {y})");
        let i = self.index(x, y);
        self.cells[i] = c;
    }

    /// Все позиции символа `c`, построчно сверху вниз.
    pub fn find_all(&self, c: char) -> Vec<(i64, i64)> {
        (0..self.h as i64)
            .flat_map(|y| (0..self.w as i64).map(move |x| (x, y)))
            .filter(|&(x, y)| self.get(x, y, ' ') == c)
            .collect()
    }

    /// Первая позиция символа `c` или `None`, если его нет.
    pub fn find(&self, c: char) -> Option<(i64, i64)> {
        self.find_all(c).into_iter().next()
    }

    /// Число клеток с символом `c`.
    pub fn count(&self, c: char) -> i64 {
        self.cells.iter().filter(|&&x| x == c).count() as i64
    }

    /// Текстовое представление для отладки.
    pub fn show(&self) -> String {
        (0..self.h)
            .map(|y| {
                self.cells[y * self.w..(y + 1) * self.w]
                    .iter()
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:direction_vectors -->
- 2020/17 Conway Cubes ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_17.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_17.cpp)) — Ключ-индекс по (x,y,z,w) в плотном массиве (C) или бит-упакованный ключ (x<<24 | y<<16 | z<<8 | w) в unordered_map (C++…
- 2022/18 Boiling Boulders ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_18.py)) — Внешняя поверхность = грани, соседствующие с достижимым извне воздухом; воздух помечается flood fill от угла бокса, рас…
- 2023/10 Pipe Maze ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_10.py)) — Идя по циклу с направлением, клетки слева и справа от сегмента всегда принадлежат одной и той же области (внутренней ил…
- 2024/12 Garden Groups ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_12.c)) — Регионы — компоненты связности одноцветных клеток (flood fill); периметр = число сторон клеток, у которых сосед другого…
- 2017/03 Spiral Memory ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2017/aoc_2017_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2017/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2017/aoc_2017_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2017/aoc_2017_03.cpp)) — Формула не нужна: правило поворота по знакам и модулям x, y даёт координаты шаг за шагом, а словарь координата -> значе…
- 2020/11 Seating System ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_11.c)) — Классический клеточный автомат с двойной буферизацией и флагом изменений; часть 2 меняет только подсчёт соседей (лучи д…
- 2020/12 Rain Risk ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_12.c)) — Поворот на 90° — это перестановка (dx,dy) -> (-dy,dx); во второй части все команды, кроме F, двигают waypoint, а F двиг…
- 2021/09 Smoke Basin ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_09.py)) — Локальный минимум ищется векторно через df - df.shift по 4 направлениям; бассейны — компоненты связности, ограниченные…
- 2021/11 Dumbo Octopus ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_11.py)) — Цикл while (arr > 9).any() с пакетной обработкой новых вспышек заменяет очередь: вспыхнувшие обнуляются и исключаются и…
- 2022/09 Rope Bridge ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_09.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day09/src/lib.rs)) — Одно правило покрывает все случаи: если |dx| > 1 или |dy| > 1, хвост сдвигается на (sign(dx), sign(dy)); длина верёвки…
- 2022/12 Hill Climbing Algorithm ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_12.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_12.c)) — Часть 2 - просто multi-source BFS: положить в очередь все клетки 'a' (альтернатива - обратный BFS от E с обратным огран…
- 2023/03 Gear Ratios ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2023/aoc_2023_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_03.cpp)) — Число и символ соседствуют <=> среди 8 соседей любой цифры числа есть символ; для шестерён идти от '*', а клетки уже пр…
- 2024/06 Guard Gallivant ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_06.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_06.cpp)) — Препятствие имеет смысл ставить только на клетках пути из части 1; зацикливание — повтор пары (позиция, направление), а…
- 2024/08 Resonant Collinearity ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_08.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_08.cpp)) — Антиузлы — точки p1 + k*(p1-p2) на прямой через пару; часть 1 — k = +-1, часть 2 — все k, включая k = 0 (сами антенны).
- 2024/10 Hoof It ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_10.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_10.cpp)) — Высота строго растёт на 1, поэтому циклов нет и путь короче 9 шагов: часть 1 — достижимость (set), часть 2 — подсчёт пу…
- …и ещё 6 задач — полный список в [каталоге](catalog.md) или в `tasks.csv` (столбец `algos` содержит `direction_vectors`)
<!-- /AUTO -->



<a id="alg-rotate_flip"></a>
### Поворот и отражение

**Сигналы.** Наклонить платформу, повернуть ключ, отразить фигуру; четыре ориентации чего-либо.

<!-- AUTO:code:grid::rotate_cw -->
```rust
/// Поворот матрицы на 90° по часовой стрелке.
pub fn rotate_cw<T: Clone>(m: &[Vec<T>]) -> Vec<Vec<T>> {
    let h = m.len();
    let w = m.first().map_or(0, Vec::len);
    (0..w)
        .map(|x| (0..h).rev().map(|y| m[y][x].clone()).collect())
        .collect()
}
```
<!-- /AUTO -->



<!-- AUTO:code:grid::flip_h -->
```rust
/// Отражение матрицы по горизонтали (каждая строка наоборот).
pub fn flip_h<T: Clone>(m: &[Vec<T>]) -> Vec<Vec<T>> {
    m.iter()
        .map(|row| row.iter().rev().cloned().collect())
        .collect()
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:rotate_flip -->
- 2025/12 Christmas Tree Farm ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day12/src/part1.rs)) — Нижняя оценка площади (каждый пакет занимает ровно 9 клеток, суммарно 9 * сумма количеств) — необходимое условие, котор…
- 2016/08 Two-Factor Authentication ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_08.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_08.c)) — Часть 2 не требует нового кода — достаточно вывести итоговую сетку символами и прочитать буквы.
- 2021/13 Transparent Origami ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_13.py)) — Сгиб вдоль оси = отражение одной половины и наложение (сумма / логическое ИЛИ) на другую; координаты достаточно хранить…
<!-- /AUTO -->



<a id="alg-line_raycast"></a>
### Луч по направлению

**Сигналы.** «Видна ли клетка с края», «сколько до препятствия», «кто первый в линии».

<!-- AUTO:code:grid::ray -->
```rust
/// Клетки по лучу из `(x, y)` в направлении `d` до края сетки.
pub fn ray(g: &Grid, p: (i64, i64), d: (i64, i64)) -> impl Iterator<Item = (i64, i64)> {
    let mut cur = if d == (0, 0) {
        None
    } else {
        p.0.checked_add(d.0).zip(p.1.checked_add(d.1))
    };
    std::iter::from_fn(move || {
        let pos = cur?;
        if g.in_bounds(pos.0, pos.1) {
            cur = pos.0.checked_add(d.0).zip(pos.1.checked_add(d.1));
            Some(pos)
        } else {
            None
        }
    })
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:line_raycast -->
- 2024/15 Warehouse Woes ([cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_15.cpp)) — Часть 1: цепочку не нужно двигать целиком — достаточно найти свободную клетку за ней и протащить swap-ами; часть 2 треб…
- 2020/11 Seating System ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_11.c)) — Классический клеточный автомат с двойной буферизацией и флагом изменений; часть 2 меняет только подсчёт соседей (лучи д…
- 2022/08 Treetop Tree House ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_08.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day08/src/main.rs)) — Видимость - бегущий максимум при обходе строки/столбца с каждого края; scenic score - число шагов до первого дерева не…
- 2024/08 Resonant Collinearity ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_08.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_08.cpp)) — Антиузлы — точки p1 + k*(p1-p2) на прямой через пару; часть 1 — k = +-1, часть 2 — все k, включая k = 0 (сами антенны).
- 2024/04 Ceres Search ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2024/src/aoc_2024_04.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_04.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_04.cpp)) — Часть 2 ищется по центральной 'A' и 4 поворотам пары диагоналей; коды 'M' и 'S' отличаются на 6, поэтому достаточно abs…
<!-- /AUTO -->



<a id="alg-line_drawing"></a>
### Линия между клетками

**Сигналы.** Отметить все клетки отрезка: следы проводов, падающий песок, диагональ корабля.

<!-- AUTO:code:grid::line_cells -->
```rust
/// Клетки прямой от `a` до `b` включительно (горизонталь, вертикаль или диагональ 45°).
pub fn line_cells(a: (i64, i64), b: (i64, i64)) -> Vec<(i64, i64)> {
    let adx = a.0.abs_diff(b.0);
    let ady = a.1.abs_diff(b.1);
    assert!(
        adx == 0 || ady == 0 || adx == ady,
        "line_cells поддерживает только горизонтали, вертикали и диагонали 45°: {a:?} -> {b:?}"
    );
    let dx = (i128::from(b.0) - i128::from(a.0)).signum() as i64;
    let dy = (i128::from(b.1) - i128::from(a.1)).signum() as i64;
    let steps = i64::try_from(adx.max(ady)).expect("line_cells: отрезок слишком длинный");
    (0..=steps).map(|i| (a.0 + dx * i, a.1 + dy * i)).collect()
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:line_drawing -->
- 2018/03 No Matter How You Slice It ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day03/src/main.rs) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2018/aoc_2018_03.cpp)) — Одна сетка счётчиков решает обе части: перекрытия — клетки >= 2, искомый прямоугольник — все клетки равны 1.
- 2021/05 Hydrothermal Venture ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_05.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_05.c)) — Достаточно счётчика на точку (плотный 2D-массив или hash по Point); диагонали 45° отмечаются синхронным шагом по x и y.
- 2022/14 Regolith Reservoir ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_14.py)) — defaultdict(lambda: '.') - бесконечная сетка; пол в части 2 моделируется условием 'y == max_y + 1 -> остановиться'; час…
<!-- /AUTO -->



<a id="alg-segment_intersection"></a>
### Пересечение отрезков

**Сигналы.** Два пути-ломаные; спрашивают, где они пересекаются или где ближе всего проходят.

<!-- AUTO:code:grid::intersect -->
```rust
/// Точка пересечения отрезков `ab` и `cd` или `None` (параллельны или не пересекаются).
pub fn intersect(a: (i64, i64), b: (i64, i64), c: (i64, i64), d: (i64, i64)) -> Option<(f64, f64)> {
    let r = (
        i128::from(b.0) - i128::from(a.0),
        i128::from(b.1) - i128::from(a.1),
    );
    let s = (
        i128::from(d.0) - i128::from(c.0),
        i128::from(d.1) - i128::from(c.1),
    );
    let cross = |p: (i128, i128), q: (i128, i128)| -> i128 {
        p.0.checked_mul(q.1)
            .and_then(|lhs| p.1.checked_mul(q.0).and_then(|rhs| lhs.checked_sub(rhs)))
            .expect("intersect: переполнение координат")
    };
    let denom = cross(r, s);
    if denom == 0 {
        return None;
    }
    let ac = (
        i128::from(c.0) - i128::from(a.0),
        i128::from(c.1) - i128::from(a.1),
    );
    let t_num = cross(ac, s);
    let u_num = cross(ac, r);
    let in_unit = |num: i128| {
        if denom > 0 {
            (0..=denom).contains(&num)
        } else {
            (denom..=0).contains(&num)
        }
    };
    if in_unit(t_num) && in_unit(u_num) {
        let t = t_num as f64 / denom as f64;
        Some((a.0 as f64 + t * r.0 as f64, a.1 as f64 + t * r.1 as f64))
    } else {
        None
    }
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:segment_intersection -->
- 2019/03 Crossed Wires ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2019/aoc_2019_03.cpp)) — Проход по клеткам с запоминанием номера шага первого посещения решает обе части; минимум суммы шагов берётся только по…
<!-- /AUTO -->



<a id="alg-shoelace_area"></a>
### Площадь многоугольника и теорема Пика

**Сигналы.** Замкнутый контур на целой решётке; «сколько точек внутри».

**Рецепт.** Вычислите удвоенную площадь `area2` по формуле шнурования. Если на границе `b` решётчатых точек, внутри лежит `(area2 - b + 2) / 2` точек.

<!-- AUTO:code:math::shoelace_area2 -->
```rust
/// Удвоенная площадь решётчатого многоугольника при любом направлении обхода.
pub fn shoelace_area2(points: &[(i64, i64)]) -> i128 {
    // Переносы промежуточной суммы могут сократиться к концу обхода.
    let (mut high, mut low) = (0i64, 0i128);
    for (&(x, y), &(next_x, next_y)) in points.iter().zip(points.iter().cycle().skip(1)) {
        let cross = i128::from(x) * i128::from(next_y) - i128::from(next_x) * i128::from(y);
        let (sum, carry) = low.overflowing_add(cross);
        if carry {
            high += if cross < 0 { -1 } else { 1 };
        }
        low = sum;
    }
    assert_eq!(high, 0, "удвоенная площадь не помещается в i128");
    low.checked_abs()
        .expect("удвоенная площадь не помещается в i128")
}
```
<!-- /AUTO -->



<!-- AUTO:code:math::pick_interior_from_area2 -->
```rust
/// Теорема Пика для простого решётчатого многоугольника. Вход — удвоенная площадь
/// из `shoelace_area2` и число решётчатых точек на границе.
pub fn pick_interior_from_area2(area2: i128, boundary: i64) -> i128 {
    (area2 - i128::from(boundary) + 2) / 2
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:shoelace_area -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->



<a id="alg-coordinate_transform"></a>
### Преобразование координат

**Сигналы.** Шестиугольники, «диагональные» ряды, трёхмерные и четырёхмерные карманы, повороты на 90°.

**Рецепт.** Кубические координаты для шестиугольников (`q`, `r`, `s` с суммой 0); для рядов, идущих под 45°, — поворот осей: `u = x + y`, `v = x - y`. Поворот точки на 90° по часовой стрелке: `(-y, x)`.

**У автора.**
<!-- AUTO:algos:coordinate_transform -->
- 2020/17 Conway Cubes ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_17.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2020/aoc_2020_17.cpp)) — Ключ-индекс по (x,y,z,w) в плотном массиве (C) или бит-упакованный ключ (x<<24 | y<<16 | z<<8 | w) в unordered_map (C++…
- 2024/15 Warehouse Woes ([cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_15.cpp)) — Часть 1: цепочку не нужно двигать целиком — достаточно найти свободную клетку за ней и протащить swap-ами; часть 2 треб…
- 2020/12 Rain Risk ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_12.c)) — Поворот на 90° — это перестановка (dx,dy) -> (-dy,dx); во второй части все команды, кроме F, двигают waypoint, а F двиг…
<!-- /AUTO -->



<a id="alg-manhattan_distance"></a>
### Манхэттенское расстояние

**Сигналы.** Расстояние по сетке без диагоналей; сумма расстояний до всех точек.

<!-- AUTO:code:grid::manhattan -->
```rust
/// Расстояние городских кварталов: `|dx| + |dy|`.
pub fn manhattan(a: (i64, i64), b: (i64, i64)) -> i64 {
    let dist = u128::from(a.0.abs_diff(b.0)) + u128::from(a.1.abs_diff(b.1));
    i64::try_from(dist).expect("manhattan: расстояние не помещается в i64")
}
```
<!-- /AUTO -->



**У автора.**
<!-- AUTO:algos:manhattan_distance -->
- 2017/03 Spiral Memory ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2017/aoc_2017_03.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2017/day03/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2017/aoc_2017_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2017/aoc_2017_03.cpp)) — Формула не нужна: правило поворота по знакам и модулям x, y даёт координаты шаг за шагом, а словарь координата -> значе…
- 2018/06 Chronal Coordinates ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2018/day06/src/lib.rs)) — Область конечна, только если точка не получила ни одной граничной клетки прямоугольника — дополнительные проходы не нуж…
- 2019/03 Crossed Wires ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_03.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2019/aoc_2019_03.cpp)) — Проход по клеткам с запоминанием номера шага первого посещения решает обе части; минимум суммы шагов берётся только по…
- 2020/12 Rain Risk ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_12.c)) — Поворот на 90° — это перестановка (dx,dy) -> (-dy,dx); во второй части все команды, кроме F, двигают waypoint, а F двиг…
- 2023/11 Cosmic Expansion ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_11.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2023/aoc_2023_11.cpp)) — Не расширять сетку: хранить индексы пустых линий и добавлять (multiplier-1) за каждую пустую линию на отрезке между пар…
- 2016/01 No Time for a Taxicab ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2016/aoc_2016_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2016/day01/src/part1.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2016/aoc_2016_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2016/aoc_2016_01.cpp)) — Поворот на 90° — это ±1 по индексу в циклическом списке направлений; для поиска повторного посещения нужно шагать по кл…
<!-- /AUTO -->



---

## Прочее

<a id="alg-recursion"></a>
### Рекурсия и «разделяй и властвуй»

**Сигналы.** Структура естественно рекурсивна: вложенные скобки, дерево, половина задачи.

**Рецепт.** Рекурсивная функция с базовым случаем; для большой глубины — явный стек.

**У автора.**
<!-- AUTO:algos:recursion -->
- 2025/11 Reactor ([rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2025/day11/src/part2.rs)) — Путей астрономически много, но обязательные узлы (fft, dac) и узлы высокой степени делят граф на маленькие куски: доста…
- 2021/16 Packet Decoder ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_16.py)) — Битовый поток удобно держать строкой и возвращать остаток из рекурсии; для оператора с 15-битной длиной подпакеты читаю…
- 2022/21 Monkey Math ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_21.py)) — Каждая обезьяна используется один раз, поэтому значение ветки - аффинная функция humn: двух вычислений достаточно для л…
- 2019/06 Universal Orbit Map ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_06.c)) — Число прямых и непрямых орбит равно сумме глубин всех узлов, то есть сумме размеров поддеревьев; достаточно дерева дете…
- 2020/07 Handy Haversacks ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2020/aoc_2020_07.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2020/aoc_2020_07.c)) — Один словарь/хэш 'цвет -> {цвет: количество}' обслуживает обе части: обратный поиск родителей и прямой рекурсивный подс…
- 2021/09 Smoke Basin ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_09.py)) — Локальный минимум ищется векторно через df - df.shift по 4 направлениям; бассейны — компоненты связности, ограниченные…
- 2024/11 Plutonian Pebbles ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_11.py) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_11.cpp)) — Считать не список камней, а число камней после t миганий для одного камня с memo по (stone, times) — состояний мало, эк…
- 2019/01 The Tyranny of the Rocket Equation ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2019/aoc_2019_01.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2019/day01/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_01.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2019/aoc_2019_01.cpp)) — Топливо для топлива убывает примерно в 3 раза за шаг — достаточно цикла или рекурсии до нулевого значения.
<!-- /AUTO -->



<a id="alg-tree_traversal"></a>
### Обход дерева

**Сигналы.** Данные образуют дерево или вложенную структуру; результат считается снизу вверх.

**Рецепт.** Спуститься к листьям, свернуть значения на обратном пути. Глубину удобно передавать параметром.

**У автора.**
<!-- AUTO:algos:tree_traversal -->
- 2021/18 Snailfish ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_18.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_18.c)) — Вместо двоичного дерева — плоский список листьев с глубиной: explode/split — локальные операции вставки/удаления над со…
- 2021/16 Packet Decoder ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_16.py)) — Битовый поток удобно держать строкой и возвращать остаток из рекурсии; для оператора с 15-битной длиной подпакеты читаю…
- 2022/21 Monkey Math ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_21.py)) — Каждая обезьяна используется один раз, поэтому значение ветки - аффинная функция humn: двух вычислений достаточно для л…
- 2019/06 Universal Orbit Map ([c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2019/aoc_2019_06.c)) — Число прямых и непрямых орбит равно сумме глубин всех узлов, то есть сумме размеров поддеревьев; достаточно дерева дете…
<!-- /AUTO -->



<a id="alg-scoring_eval"></a>
### Подсчёт стоимости

**Сигналы.** Оценка позиции, руки, слова: «сколько стоит этот вариант».

**Рецепт.** Одна функция `score(candidate) -> i64`; перебор вариантов выбирает экстремум.

**У автора.**
<!-- AUTO:algos:scoring_eval -->
- 2021/08 Seven Segment Search ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_08.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_08.c)) — Представить шаблон как множество сегментов (или битовую маску): длина + мощность пересечения с 1 и 4 однозначно определ…
- 2022/11 Monkey in the Middle ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_11.py)) — Чтобы числа не росли, worry level берётся по модулю произведения (НОК) всех делителей тестов - результат теста на делим…
- 2024/15 Warehouse Woes ([cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_15.cpp)) — Часть 1: цепочку не нужно двигать целиком — достаточно найти свободную клетку за ней и протащить swap-ами; часть 2 треб…
- 2021/04 Giant Squid ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_04.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_04.c)) — Пометку можно хранить прямо в клетке (-1): сумма строки/столбца -5 сигнализирует о бинго, а сумма неотмеченных = сумма…
- 2021/10 Syntax Scoring ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2021/aoc_2021_10.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2021/aoc_2021_10.c)) — Обе части получаются из одного прохода со стеком: ошибка — первая несовпавшая закрывающая, автодополнение — оставшийся…
- 2022/10 Cathode-Ray Tube ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_10.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day10/src/lib.rs)) — addx занимает 2 такта, а X меняется после них: достаточно держать X неизменным в течение wait (1|2) тактов инструкции;…
- 2023/07 Camel Cards ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2023/aoc_2023_07.py)) — Сила руки — отсортированный по убыванию вектор частот; один sorted() с ключом [частоты, силы карт по порядку] даёт полн…
- 2024/14 Restroom Redoubt ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2024/aoc_2024_14.py) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2024/aoc_2024_14.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2024/aoc_2024_14.cpp)) — Позиция после k шагов считается по модулю без пошаговой симуляции; для части 2 автор использует эвристику 'никакие два…
- 2022/02 Rock Paper Scissors ([py](https://github.com/happycoder74/adventofcode/blob/e4c1e40/python/y2022/aoc_2022_02.py) [rs](https://github.com/happycoder74/adventofcode/blob/e4c1e40/Rust/2022/day02/src/main.rs) [c](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C/2022/aoc_2022_02.c) [cpp](https://github.com/happycoder74/adventofcode/blob/e4c1e40/C++/2022/aoc_2022_02.cpp)) — Обе части - таблицы 3x3: очки исхода и обратная таблица 'исход -> фигура'; индексы получаются вычитанием 'A'/'X' из бук…
<!-- /AUTO -->



<a id="alg-perf_tuning"></a>
### Когда решение работает слишком долго

Порядок действий, от частого к редкому:

1. **Сборка в режиме release.** `cargo run --release`: разница в 10–50 раз.
2. **Оценка порядка роста.** Посчитайте число операций; если оно квадратичное или хуже — меняйте алгоритм, а не константы.
3. **Структура данных.** Список с поиском внутри — на множество; `list.pop(0)` в Python — на `deque`; выделение вектора на каждую клетку — на один проход.
4. **Повторная работа.** То, что считается заново на каждом шаге, выносится в предвычисления или кэш.
5. **Копирование состояния.** Полное клонирование на каждом шаге — на изменение на месте.
6. **Рост масштаба во второй части.** Цикл или формула вместо перебора.

В репозитории автора лишь шесть задач из 126 помечены как требовавшие ручной оптимизации.
Разбор случаев, где решение автора работало медленнее нужного, — в [patterns.md](patterns.md).

**У автора.**
<!-- AUTO:algos:perf_tuning -->
— в изученном репозитории не встречалось.
<!-- /AUTO -->


