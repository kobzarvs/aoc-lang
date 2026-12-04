import type { BuiltinDoc, MemberDoc, ReceiverKind } from '../domain/schemas';

/**
 * Compiler-verified dot-members (methods and properties) grouped by receiver type.
 * Mirrors `aoclang-core/src/infer/collections.rs` (`attr` & `method`).
 */
export const AOCLANG_MEMBERS: readonly MemberDoc[] = [
  // ---- List<T>
  { name: 'append', receiver: 'List', kind: 'method', params: '(x)', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 20, summaryRu: 'Добавляет элемент x в конец списка на месте.' },
  { name: 'pop', receiver: 'List', kind: 'method', params: '([idx])', returnType: 'T', takesArgs: 'optional', mutates: true, boost: 18, summaryRu: 'Удаляет и возвращает последний элемент (или элемент по индексу idx).' },
  { name: 'sort', receiver: 'List', kind: 'method', params: '([key=...], [reverse=false])', returnType: 'Unit', takesArgs: 'optional', mutates: true, boost: 17, summaryRu: 'Сортирует список на месте (поддерживает key= и reverse=true).' },
  { name: 'map', receiver: 'List', kind: 'method', params: '(f)', returnType: 'List<U>', takesArgs: 'required', boost: 17, summaryRu: 'Применяет функцию f к каждому элементу и возвращает новый список.' },
  { name: 'filter', receiver: 'List', kind: 'method', params: '(pred)', returnType: 'List<T>', takesArgs: 'required', boost: 16, summaryRu: 'Возвращает новый список из элементов, для которых pred(x) истинно.' },
  { name: 'extend', receiver: 'List', kind: 'method', params: '(xs)', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 16, summaryRu: 'Добавляет все элементы списка xs в конец текущего списка на месте.' },
  { name: 'sorted', receiver: 'List', kind: 'method', params: '([key=...], [reverse=false], [first=k])', returnType: 'List<T>', takesArgs: 'optional', boost: 15, summaryRu: 'Возвращает отсортированную копию списка (first=k берёт k лучших).' },
  { name: 'to_set', receiver: 'List', kind: 'method', params: '()', returnType: 'Set<T>', takesArgs: 'none', boost: 15, summaryRu: 'Преобразует список в множество уникальных элементов Set<T>.' },
  { name: 'count', receiver: 'List', kind: 'method', params: '(x)', returnType: 'Int', takesArgs: 'required', boost: 14, summaryRu: 'Подсчитывает количество вхождений значения x в список.' },
  { name: 'any', receiver: 'List', kind: 'method', params: '(pred)', returnType: 'Bool', takesArgs: 'required', boost: 14, summaryRu: 'Истинно, если хотя бы для одного элемента pred(x) == true.' },
  { name: 'all', receiver: 'List', kind: 'method', params: '(pred)', returnType: 'Bool', takesArgs: 'required', boost: 14, summaryRu: 'Истинно, если для всех элементов pred(x) == true.' },
  { name: 'nums', receiver: 'List', kind: 'method', params: '()', returnType: 'List<Int>', takesArgs: 'none', itemConstraint: 'Str', boost: 14, summaryRu: 'Извлекает все целые числа со знаком из списка строк (List<Str>).' },
  { name: 'reverse', receiver: 'List', kind: 'method', params: '()', returnType: 'Unit', takesArgs: 'none', mutates: true, boost: 13, summaryRu: 'Разворачивает порядок элементов списка на месте.' },
  { name: 'find', receiver: 'List', kind: 'method', params: '(pred)', returnType: 'T?', takesArgs: 'required', boost: 13, summaryRu: 'Первый элемент, для которого pred(x) истинно, или null.' },
  { name: 'insert', receiver: 'List', kind: 'method', params: '(idx, x)', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 12, summaryRu: 'Вставляет элемент x в позицию idx со сдвигом хвоста на месте.' },
  { name: 'remove', receiver: 'List', kind: 'method', params: '(x)', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 12, summaryRu: 'Удаляет первое вхождение значения x из списка на месте.' },
  { name: 'fold', receiver: 'List', kind: 'method', params: '(init, f)', returnType: 'A', takesArgs: 'required', boost: 12, summaryRu: 'Свёртка слева: f(acc, x) начиная с начального значения init.' },
  { name: 'count_if', receiver: 'List', kind: 'method', params: '(pred)', returnType: 'Int', takesArgs: 'required', boost: 12, summaryRu: 'Количество элементов списка, удовлетворяющих предикату pred.' },
  { name: 'enumerate', receiver: 'List', kind: 'method', params: '()', returnType: 'List<(Int, T)>', takesArgs: 'none', boost: 12, summaryRu: 'Список пар (индекс, элемент).' },
  { name: 'reduce', receiver: 'List', kind: 'method', params: '(f, init)', returnType: 'A', takesArgs: 'required', boost: 11, summaryRu: 'Свёртка слева: принимает сначала функцию f(acc, x), затем init.' },
  { name: 'flat_map', receiver: 'List', kind: 'method', params: '(f)', returnType: 'List<U>', takesArgs: 'required', boost: 11, summaryRu: 'Применяет f(x) -> List<U> к каждому элементу и склеивает результаты.' },
  { name: 'filter_map', receiver: 'List', kind: 'method', params: '(f)', returnType: 'List<U>', takesArgs: 'required', boost: 11, summaryRu: 'Применяет f(x) -> U? и оставляет только не-null результаты.' },
  { name: 'windows', receiver: 'List', kind: 'method', params: '(k)', returnType: 'List<List<T>>', takesArgs: 'required', boost: 11, summaryRu: 'Все перекрывающиеся скользящие окна длины k.' },
  { name: 'chunks', receiver: 'List', kind: 'method', params: '(k)', returnType: 'List<List<T>>', takesArgs: 'required', boost: 11, summaryRu: 'Разбивает список на неперекрывающиеся куски длины k.' },
  { name: 'index', receiver: 'List', kind: 'method', params: '(x)', returnType: 'Int', takesArgs: 'required', boost: 10, summaryRu: 'Индекс первого вхождения x в списке (или -1, если не найден).' },
  { name: 'take', receiver: 'List', kind: 'method', params: '(n)', returnType: 'List<T>', takesArgs: 'required', boost: 10, summaryRu: 'Возвращает первые n элементов списка.' },
  { name: 'drop', receiver: 'List', kind: 'method', params: '(n)', returnType: 'List<T>', takesArgs: 'required', boost: 10, summaryRu: 'Возвращает список без первых n элементов.' },
  { name: 'indices', receiver: 'List', kind: 'method', params: '()', returnType: 'List<Int>', takesArgs: 'none', boost: 9, summaryRu: 'Список индексов [0, 1, ..., len - 1].' },
  { name: 'scan', receiver: 'List', kind: 'method', params: '(init, f)', returnType: 'List<A>', takesArgs: 'required', boost: 9, summaryRu: 'Префиксная свёртка: список всех промежуточных аккумуляторов.' },
  { name: 'rotate', receiver: 'List', kind: 'method', params: '(k, [dir=LEFT])', returnType: 'List<T>', takesArgs: 'required', boost: 9, summaryRu: 'Циклически сдвигает копию списка на k шагов (LEFT или RIGHT).' },
  { name: 'partition', receiver: 'List', kind: 'method', params: '(pred)', returnType: '(List<T>, List<T>)', takesArgs: 'required', boost: 8, summaryRu: 'Делит список на пару (подходящие, неподходящие) по предикату pred.' },
  { name: 'sorted!', receiver: 'List', kind: 'method', params: '([key=...], [reverse=false], [first=k])', returnType: 'Unit', takesArgs: 'optional', mutates: true, boost: 8, summaryRu: 'Сортирует список на месте (с поддержкой first=k).' },
  { name: 'rotate!', receiver: 'List', kind: 'method', params: '(k, [dir=LEFT])', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 8, summaryRu: 'Циклически сдвигает список на k шагов на месте.' },
  { name: 'rotate_to', receiver: 'List', kind: 'method', params: '(val, [dir=LEFT])', returnType: '(List<T>, Int)', takesArgs: 'required', boost: 7, summaryRu: 'Возвращает (сдвинутый_список, шаги) до появления val в начале.' },
  { name: 'rotate_to!', receiver: 'List', kind: 'method', params: '(val, [dir=LEFT])', returnType: 'Int', takesArgs: 'required', mutates: true, boost: 7, summaryRu: 'Циклически вращает список на месте до элемента val и возвращает число шагов.' },
  { name: 'rle', receiver: 'List', kind: 'method', params: '()', returnType: 'List<(T, Int)>', takesArgs: 'none', boost: 7, summaryRu: 'Кодирование длин серий: пары (элемент, длина_подряд).' },
  { name: 'count_distinct_by', receiver: 'List', kind: 'method', params: '(key_fn)', returnType: 'Int', takesArgs: 'required', boost: 7, summaryRu: 'Число различных значений ключа key_fn(x) среди элементов списка.' },
  { name: 'roll', receiver: 'List', kind: 'method', params: '(k, [dir=LEFT])', returnType: 'List<T>', takesArgs: 'required', boost: 6, summaryRu: 'Синоним rotate: циклический сдвиг копии списка на k шагов.' },
  { name: 'roll!', receiver: 'List', kind: 'method', params: '(k, [dir=LEFT])', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 5, summaryRu: 'Синоним rotate!: циклический сдвиг списка на месте.' },
  { name: 'roll_to', receiver: 'List', kind: 'method', params: '(val, [dir=LEFT])', returnType: '(List<T>, Int)', takesArgs: 'required', boost: 5, summaryRu: 'Синоним rotate_to: сдвигает копию списка до элемента val.' },
  { name: 'roll_to!', receiver: 'List', kind: 'method', params: '(val, [dir=LEFT])', returnType: 'Int', takesArgs: 'required', mutates: true, boost: 5, summaryRu: 'Синоним rotate_to!: сдвигает список на месте до элемента val.' },

  // ---- Str
  { name: 'lines', receiver: 'Str', kind: 'method', params: '()', returnType: 'List<Str>', takesArgs: 'none', boost: 20, summaryRu: 'Разбивает текст на список строк без переводов строк.' },
  { name: 'nums', receiver: 'Str', kind: 'method', params: '()', returnType: 'List<Int>', takesArgs: 'none', boost: 19, summaryRu: 'Извлекает все целые числа со знаком из строки или всего текста.' },
  { name: 'split', receiver: 'Str', kind: 'method', params: '([sep])', returnType: 'List<Str>', takesArgs: 'optional', boost: 19, summaryRu: 'Делит строку по разделителю sep (без аргумента — по пробелам).' },
  { name: 'blocks', receiver: 'Str', kind: 'method', params: '()', returnType: 'List<List<Str>>', takesArgs: 'none', boost: 18, summaryRu: 'Разбивает вход на абзацы по пустой строке (\\n\\n).' },
  { name: 'words', receiver: 'Str', kind: 'method', params: '()', returnType: 'List<Str>', takesArgs: 'none', boost: 17, summaryRu: 'Разбивает строку по пробельным символам.' },
  { name: 'chars', receiver: 'Str', kind: 'method', params: '()', returnType: 'List<Char>', takesArgs: 'none', boost: 16, summaryRu: 'Разбивает строку на список символов List<Char>.' },
  { name: 'int', receiver: 'Str', kind: 'method', params: '()', returnType: 'Int', takesArgs: 'none', boost: 16, summaryRu: 'Преобразует строку в целое число Int.' },
  { name: 'parse', receiver: 'Str', kind: 'method', params: '("tpl")', returnType: 'Opt<...>', takesArgs: 'required', boost: 16, summaryRu: 'Разбирает строку по шаблону "{word} {int}" (возвращает кортеж или null).' },
  { name: 'strip', receiver: 'Str', kind: 'method', params: '()', returnType: 'Str', takesArgs: 'none', boost: 15, summaryRu: 'Удаляет пробельные символы в начале и конце строки.' },
  { name: 'scan', receiver: 'Str', kind: 'method', params: '("tpl")', returnType: 'List<...>', takesArgs: 'required', boost: 15, summaryRu: 'Находит все непересекающиеся совпадения шаблона в строке.' },
  { name: 'replace', receiver: 'Str', kind: 'method', params: '(old, new)', returnType: 'Str', takesArgs: 'required', boost: 14, summaryRu: 'Заменяет все вхождения подстроки old на new.' },
  { name: 'starts', receiver: 'Str', kind: 'method', params: '(prefix)', returnType: 'Bool', takesArgs: 'required', boost: 14, summaryRu: 'Проверяет, начинается ли строка с префикса prefix.' },
  { name: 'ends', receiver: 'Str', kind: 'method', params: '(suffix)', returnType: 'Bool', takesArgs: 'required', boost: 14, summaryRu: 'Проверяет, заканчивается ли строка суффиксом suffix.' },
  { name: 'matches', receiver: 'Str', kind: 'method', params: '("tpl")', returnType: 'Bool', takesArgs: 'required', boost: 14, summaryRu: 'Проверяет, соответствует ли вся строка шаблону.' },
  { name: 'find', receiver: 'Str', kind: 'method', params: '(sub)', returnType: 'Int', takesArgs: 'required', boost: 13, summaryRu: 'Индекс первого вхождения подстроки sub (или -1, если не найдена).' },
  { name: 'join', receiver: 'Str', kind: 'method', params: '(parts)', returnType: 'Str', takesArgs: 'required', boost: 13, summaryRu: 'Соединяет список строк parts через текущую строку-разделитель.' },
  { name: 'code', receiver: 'Str', kind: 'method', params: '()', returnType: 'Int', takesArgs: 'none', boost: 12, summaryRu: 'Unicode-код односимвольной строки (например, "0".code()).' },
  { name: 'float', receiver: 'Str', kind: 'method', params: '()', returnType: 'Float', takesArgs: 'none', boost: 10, summaryRu: 'Преобразует строку в число с плавающей точкой Float.' },
  { name: 'upper', receiver: 'Str', kind: 'method', params: '()', returnType: 'Str', takesArgs: 'none', boost: 9, summaryRu: 'Переводит строку в верхний регистр.' },
  { name: 'lower', receiver: 'Str', kind: 'method', params: '()', returnType: 'Str', takesArgs: 'none', boost: 9, summaryRu: 'Переводит строку в нижний регистр.' },
  { name: 'rotate', receiver: 'Str', kind: 'method', params: '(k, [dir=LEFT])', returnType: 'Str', takesArgs: 'required', boost: 7, summaryRu: 'Циклически сдвигает символы строки на k позиций.' },
  { name: 'rotate!', receiver: 'Str', kind: 'method', params: '(k, [dir=LEFT])', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 6, summaryRu: 'Циклически сдвигает строку на k позиций на месте.' },
  { name: 'rotate_to', receiver: 'Str', kind: 'method', params: '(ch, [dir=LEFT])', returnType: '(Str, Int)', takesArgs: 'required', boost: 6, summaryRu: 'Сдвигает копию строки до символа ch, возвращая (строка, шаги).' },
  { name: 'rotate_to!', receiver: 'Str', kind: 'method', params: '(ch, [dir=LEFT])', returnType: 'Int', takesArgs: 'required', mutates: true, boost: 6, summaryRu: 'Сдвигает строку на месте до символа ch и возвращает число шагов.' },
  { name: 'roll', receiver: 'Str', kind: 'method', params: '(k, [dir=LEFT])', returnType: 'Str', takesArgs: 'required', boost: 5, summaryRu: 'Синоним rotate: циклический сдвиг строки на k позиций.' },
  { name: 'roll!', receiver: 'Str', kind: 'method', params: '(k, [dir=LEFT])', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 4, summaryRu: 'Синоним rotate!: циклический сдвиг строки на месте.' },
  { name: 'roll_to', receiver: 'Str', kind: 'method', params: '(ch, [dir=LEFT])', returnType: '(Str, Int)', takesArgs: 'required', boost: 4, summaryRu: 'Синоним rotate_to: сдвигает копию строки до символа ch.' },
  { name: 'roll_to!', receiver: 'Str', kind: 'method', params: '(ch, [dir=LEFT])', returnType: 'Int', takesArgs: 'required', mutates: true, boost: 4, summaryRu: 'Синоним rotate_to!: сдвигает строку на месте до символа ch.' },

  // ---- Dict<K, V>
  { name: 'get', receiver: 'Dict', kind: 'method', params: '(key, default)', returnType: 'V', takesArgs: 'required', boost: 20, summaryRu: 'Возвращает значение по ключу key или default, если ключа нет.' },
  { name: 'items', receiver: 'Dict', kind: 'method', params: '()', returnType: 'List<(K, V)>', takesArgs: 'none', boost: 18, summaryRu: 'Список пар (ключ, значение).' },
  { name: 'keys', receiver: 'Dict', kind: 'method', params: '()', returnType: 'List<K>', takesArgs: 'none', boost: 17, summaryRu: 'Список всех ключей словаря.' },
  { name: 'values', receiver: 'Dict', kind: 'method', params: '()', returnType: 'List<V>', takesArgs: 'none', boost: 17, summaryRu: 'Список всех значений словаря.' },
  { name: 'pop', receiver: 'Dict', kind: 'method', params: '(key)', returnType: 'V', takesArgs: 'required', mutates: true, boost: 15, summaryRu: 'Удаляет ключ key из словаря на месте и возвращает его значение.' },
  { name: 'update', receiver: 'Dict', kind: 'method', params: '(other)', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 14, summaryRu: 'Добавляет или перезаписывает все пары из словаря other на месте.' },
  { name: 'most_common', receiver: 'Dict', kind: 'method', params: '([k])', returnType: 'List<(K, Int)>', takesArgs: 'optional', itemConstraint: 'Int', boost: 13, summaryRu: 'Ключи словаря счётчиков, отсортированные по убыванию частоты.' },
  { name: 'least_common', receiver: 'Dict', kind: 'method', params: '([k])', returnType: 'List<(K, Int)>', takesArgs: 'optional', itemConstraint: 'Int', boost: 12, summaryRu: 'Ключи словаря счётчиков, отсортированные по возрастанию частоты.' },

  // ---- Set<T>
  { name: 'add', receiver: 'Set', kind: 'method', params: '(x)', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 20, summaryRu: 'Добавляет элемент x во множество на месте.' },
  { name: 'discard', receiver: 'Set', kind: 'method', params: '(x)', returnType: 'Unit', takesArgs: 'required', mutates: true, boost: 18, summaryRu: 'Удаляет элемент x из множества, если он присутствует (без ошибки).' },

  // ---- Grid (properties + methods)
  { name: 'w', receiver: 'Grid', kind: 'property', params: '', returnType: 'Int', boost: 20, summaryRu: 'Ширина сетки (количество столбцов).' },
  { name: 'h', receiver: 'Grid', kind: 'property', params: '', returnType: 'Int', boost: 20, summaryRu: 'Высота сетки (количество строк).' },
  { name: 'rows', receiver: 'Grid', kind: 'property', params: '', returnType: 'List<Str>', boost: 17, summaryRu: 'Все строки сетки в виде списка строк List<Str>.' },
  { name: 'cols', receiver: 'Grid', kind: 'property', params: '', returnType: 'List<Str>', boost: 17, summaryRu: 'Все столбцы сетки в виде списка строк List<Str>.' },
  { name: 'find_all', receiver: 'Grid', kind: 'method', params: '(ch)', returnType: 'List<(Int, Int)>', takesArgs: 'required', boost: 19, summaryRu: 'Все координаты клеток сетки со значением ch.' },
  { name: 'neighbors', receiver: 'Grid', kind: 'method', params: '(pos, [diag=false])', returnType: 'List<(Int, Int)>', takesArgs: 'required', boost: 19, summaryRu: '4 ортогональных соседа внутри сетки (при diag=true — 8, включая диагонали).' },
  { name: 'only', receiver: 'Grid', kind: 'method', params: '(ch)', returnType: '(Int, Int)', takesArgs: 'required', boost: 18, summaryRu: 'Единственная клетка с символом ch (падает при отсутствии/дубле).' },
  { name: 'get', receiver: 'Grid', kind: 'method', params: '(pos, default)', returnType: 'Char', takesArgs: 'required', boost: 18, summaryRu: 'Безопасное чтение клетки g.get((x, y), ".") или g.get(x, y, ".").' },
  { name: 'bfs', receiver: 'Grid', kind: 'method', params: '(start, [passable=...], [diag=false])', returnType: 'Dict<(Int, Int), Int>', takesArgs: 'required', boost: 17, summaryRu: 'Обход в ширину по сетке от start: словарь расстояний до достижимых клеток.' },
  { name: 'path', receiver: 'Grid', kind: 'method', params: '(start, goal, [passable=...], [diag=false])', returnType: 'List<(Int, Int)>?', takesArgs: 'required', boost: 17, summaryRu: 'Кратчайший путь по сетке от start до goal (или null).' },
  { name: 'find', receiver: 'Grid', kind: 'method', params: '(ch)', returnType: '(Int, Int)?', takesArgs: 'required', boost: 16, summaryRu: 'Первая клетка с символом ch или null, если символ отсутствует.' },
  { name: 'regions', receiver: 'Grid', kind: 'method', params: '([diag=false])', returnType: 'List<List<(Int, Int)>>', takesArgs: 'optional', boost: 16, summaryRu: 'Разбивает сетку на связные компоненты одинаковых символов (по умолчанию 4-связные).' },
  { name: 'count', receiver: 'Grid', kind: 'method', params: '(ch)', returnType: 'Int', takesArgs: 'required', boost: 15, summaryRu: 'Количество клеток сетки со значением ch.' },
  { name: 'dijkstra', receiver: 'Grid', kind: 'method', params: '(start, cost_fn, [diag=false])', returnType: 'Dict<(Int, Int), Int>', takesArgs: 'required', boost: 15, summaryRu: 'Взвешенный поиск Дейкстры по сетке: cost_fn(a, b) -> Int | Int?.' },
  { name: 'bfs_multi', receiver: 'Grid', kind: 'method', params: '(starts, [passable=...], [diag=false])', returnType: 'Dict<(Int, Int), Int>', takesArgs: 'required', boost: 14, summaryRu: 'Мультистартовый BFS от нескольких начальных клеток.' },
  { name: 'rotate', receiver: 'Grid', kind: 'method', params: '()', returnType: 'Grid', takesArgs: 'none', boost: 13, summaryRu: 'Возвращает копию сетки, повёрнутую на 90° по часовой стрелке.' },
  { name: 'flip', receiver: 'Grid', kind: 'method', params: '()', returnType: 'Grid', takesArgs: 'none', boost: 12, summaryRu: 'Возвращает горизонтально отражённую копию сетки.' },
  { name: 'transpose', receiver: 'Grid', kind: 'method', params: '()', returnType: 'Grid', takesArgs: 'none', boost: 12, summaryRu: 'Возвращает транспонированную копию сетки (меняет x и y местами).' },
  { name: 'show', receiver: 'Grid', kind: 'method', params: '()', returnType: 'Unit', takesArgs: 'none', boost: 11, summaryRu: 'Печатает сетку построчно в вывод.' },

  // ---- RectIndex (2D prefix sums / coordinate compression)
  { name: 'any', receiver: 'RectIndex', kind: 'method', params: '(a, b, [border=true])', returnType: 'Bool', takesArgs: 'required', boost: 20, summaryRu: 'Есть ли хотя бы одна точка индекса внутри прямоугольника с углами a и b (border=false — без границ).' },
  { name: 'count', receiver: 'RectIndex', kind: 'method', params: '(a, b, [border=true])', returnType: 'Int', takesArgs: 'required', boost: 19, summaryRu: 'Число точек индекса внутри прямоугольника с углами a и b по 2D префиксным суммам (border=false — без границ).' },

  // ---- Char
  { name: 'code', receiver: 'Char', kind: 'method', params: '()', returnType: 'Int', takesArgs: 'none', boost: 20, summaryRu: 'Unicode-код символа (удобно для g[p].code() - "0".code()).' },

  // ---- Int
  { name: 'chr', receiver: 'Int', kind: 'method', params: '()', returnType: 'Char', takesArgs: 'none', boost: 20, summaryRu: 'Символ Char по его целочисленному Unicode-коду.' },
];

export const MEMBERS_BY_RECEIVER: ReadonlyMap<ReceiverKind, readonly MemberDoc[]> = (() => {
  const map = new Map<ReceiverKind, MemberDoc[]>();
  for (const member of AOCLANG_MEMBERS) {
    const list = map.get(member.receiver);
    if (list) list.push(member);
    else map.set(member.receiver, [member]);
  }
  return map;
})();

export const MEMBERS_BY_NAME: ReadonlyMap<string, readonly MemberDoc[]> = (() => {
  const map = new Map<string, MemberDoc[]>();
  for (const member of AOCLANG_MEMBERS) {
    const list = map.get(member.name);
    if (list) list.push(member);
    else map.set(member.name, [member]);
  }
  return map;
})();

/**
 * Standalone built-in functions, constants, keywords, and snippets (non-dot context).
 * Pure receiver methods live in `AOCLANG_MEMBERS`.
 */
export const AOCLANG_BUILTINS: BuiltinDoc[] = [
  // Core I/O, Conversions & Collections
  { name: 'input', kind: 'fn', signature: 'input([year], [file]) -> Str', summaryRu: 'Читает вход дня (в WASM автоматически подставляется активный тест или ваш input.txt).' },
  { name: 'print', kind: 'fn', signature: 'print(args...)', summaryRu: 'Печатает результат текущей части (последняя строка используется как ответ).' },
  { name: 'fail', kind: 'fn', signature: 'fail(msg)', summaryRu: 'Немедленно останавливает выполнение с пользовательским сообщением.' },
  { name: 'len', kind: 'fn', signature: 'len(xs) -> Int', summaryRu: 'Длина списка, строки, словаря, множества или число клеток сетки.' },
  { name: 'int', kind: 'fn', signature: 'int(x) -> Int', summaryRu: 'Преобразует значение (Float, Bool, Char, Str) в целое число Int.' },
  { name: 'float', kind: 'fn', signature: 'float(x) -> Float', summaryRu: 'Преобразует число или строку в Float.' },
  { name: 'str', kind: 'fn', signature: 'str(x) -> Str', summaryRu: 'Преобразует любое значение в строку Str.' },
  { name: 'set', kind: 'fn', signature: 'set([xs]) -> Set<T>', summaryRu: 'Создаёт пустое множество или множество из элементов списка xs.' },
  { name: 'parse', kind: 'fn', signature: 'parse("tpl {int} {word}", (a, b))', summaryRu: 'Шаблонный разбор строки в ветке match case.' },

  // Grid & Directions
  { name: 'Grid', kind: 'fn', signature: 'Grid(text_or_lines) -> Grid', summaryRu: 'Создаёт 2D-сетку символов; доступ g[x, y] или g[pos], поля g.w, g.h, g.rows, g.cols.' },
  { name: 'DIRS4', kind: 'const', signature: 'List<(Int, Int)>', summaryRu: '4 ортогональных вектора направления по часовой стрелке: [NORTH, EAST, SOUTH, WEST].' },
  { name: 'DIRS8', kind: 'const', signature: 'List<(Int, Int)>', summaryRu: '8 векторов направления вокруг клетки (включая диагонали, построчно).' },
  { name: 'NORTH', kind: 'const', signature: '(Int, Int) = (0, -1)', summaryRu: 'Вектор шага вверх (y - 1).' },
  { name: 'EAST', kind: 'const', signature: '(Int, Int) = (1, 0)', summaryRu: 'Вектор шага вправо (x + 1).' },
  { name: 'SOUTH', kind: 'const', signature: '(Int, Int) = (0, 1)', summaryRu: 'Вектор шага вниз (y + 1).' },
  { name: 'WEST', kind: 'const', signature: '(Int, Int) = (-1, 0)', summaryRu: 'Вектор шага влево (x - 1).' },
  { name: 'LEFT', kind: 'const', signature: 'Int = -1', summaryRu: 'Направление сдвига влево в rotate/roll (значение по умолчанию для dir=).' },
  { name: 'FORWARD', kind: 'const', signature: 'Int = -1', summaryRu: 'Синоним LEFT в rotate/roll: циклический сдвиг вперёд (к началу).' },
  { name: 'RIGHT', kind: 'const', signature: 'Int = 1', summaryRu: 'Направление сдвига вправо в rotate/roll (dir=RIGHT).' },
  { name: 'BACK', kind: 'const', signature: 'Int = 1', summaryRu: 'Синоним RIGHT в rotate/roll: циклический сдвиг назад (к концу).' },
  { name: 'turn_left', kind: 'fn', signature: 'turn_left(dir) -> (Int, Int)', summaryRu: 'Поворот 2D-вектора на 90° против часовой стрелки.' },
  { name: 'turn_right', kind: 'fn', signature: 'turn_right(dir) -> (Int, Int)', summaryRu: 'Поворот 2D-вектора на 90° по часовой стрелке.' },
  { name: 'turn_back', kind: 'fn', signature: 'turn_back(dir) -> (Int, Int)', summaryRu: 'Разворот 2D-вектора на 180°.' },
  { name: 'manhattan', kind: 'fn', signature: 'manhattan(a, b) -> Int', summaryRu: 'Манхэттенское расстояние |ax - bx| + |ay - by| (поддерживает 2D и 3D).' },

  // Graphs & Search
  { name: 'graph', kind: 'fn', signature: 'graph(edges) -> Dict<T, List<T>>', summaryRu: 'Строит неориентированный граф списков смежности.' },
  { name: 'digraph', kind: 'fn', signature: 'digraph(edges) -> Dict<T, List<T>>', summaryRu: 'Строит ориентированный граф списков смежности.' },
  { name: 'wgraph', kind: 'fn', signature: 'wgraph(edges) -> Dict<T, List<(T, Int)>>', summaryRu: 'Строит взвешенный неориентированный граф из троек (u, v, w).' },
  { name: 'wdigraph', kind: 'fn', signature: 'wdigraph(edges) -> Dict<T, List<(T, Int)>>', summaryRu: 'Строит взвешенный ориентированный граф из троек (u, v, w).' },
  { name: 'bfs', kind: 'fn', signature: 'bfs(start, next_fn) -> Dict<T, Int>', summaryRu: 'Обход в ширину: возвращает словарь расстояний до всех достижимых узлов.' },
  { name: 'bfs_multi', kind: 'fn', signature: 'bfs_multi(starts, next_fn) -> Dict<T, Int>', summaryRu: 'Мультистартовый BFS от списка начальных состояний.' },
  { name: 'dfs', kind: 'fn', signature: 'dfs(start, next_fn) -> List<T>', summaryRu: 'Обход в глубину: список достижимых вершин в порядке посещения.' },
  { name: 'components', kind: 'fn', signature: 'components(nodes, next_fn) -> List<List<T>>', summaryRu: 'Разбивает вершины на связные компоненты.' },
  { name: 'path', kind: 'fn', signature: 'path(start, goal_or_pred, next_fn) -> List<T>?', summaryRu: 'Кратчайший невзвешенный путь (или null, если недостижим).' },
  { name: 'dijkstra', kind: 'fn', signature: 'dijkstra(start, next_fn) -> Dict<T, Int>', summaryRu: 'Дейкстра: словарь минимальных стоимостей до всех достижимых узлов.' },
  { name: 'dijkstra_path', kind: 'fn', signature: 'dijkstra_path(start, goal_or_pred, next_fn) -> (Int, List<T>)?', summaryRu: 'Дейкстра: минимальная стоимость и один из кратчайших путей (или null).' },
  { name: 'dijkstra_best', kind: 'fn', signature: 'dijkstra_best(start, goal_or_pred, next_fn) -> (Int, Set<T>)?', summaryRu: 'Дейкстра: минимальная стоимость и множество вершин на ВСЕХ оптимальных путях.' },
  { name: 'astar', kind: 'fn', signature: 'astar(start, goal_or_pred, next_fn, h_fn) -> (Int, List<T>)?', summaryRu: 'Эвристический поиск A* с допустимой оценкой h_fn(state).' },
  { name: 'toposort', kind: 'fn', signature: 'toposort(nodes, adj) -> List<T>?', summaryRu: 'Топологическая сортировка DAG (возвращает null при наличии цикла).' },
  { name: 'count_paths', kind: 'fn', signature: 'count_paths(start, goal, next_fn) -> Int', summaryRu: 'Мгновенный подсчёт всех путей в DAG с мемоизацией за O(V + E).' },
  { name: 'max_clique', kind: 'fn', signature: 'max_clique(adj) -> List<T>', summaryRu: 'Поиск максимальной клики графа алгоритмом Брона–Кербоша.' },

  // Intervals, Simulation & Math
  { name: 'merge_intervals', kind: 'fn', signature: 'merge_intervals(ivs) -> List<(Int, Int)>', summaryRu: 'Объединяет пересекающиеся и стыкующиеся полуоткрытые интервалы [lo, hi).' },
  { name: 'subtract_intervals', kind: 'fn', signature: 'subtract_intervals(a, b) -> List<(Int, Int)>', summaryRu: 'Вычитает интервалы b из набора интервалов a.' },
  { name: 'covered_len', kind: 'fn', signature: 'covered_len(ivs) -> Int', summaryRu: 'Суммарная длина объединённых полуоткрытых интервалов.' },
  { name: 'bsearch', kind: 'fn', signature: 'bsearch(lo, hi, pred) -> Int', summaryRu: 'Наименьшее целое x ∈ [lo, hi), для которого pred(x) == true.' },
  { name: 'cycle', kind: 'fn', signature: 'cycle(seed, step_fn) -> (Int, Int)', summaryRu: 'Находит (mu, period) — длину входа и период цикла для прыжка на 10⁹ шагов.' },
  { name: 'fixpoint', kind: 'fn', signature: 'fixpoint(seed, step_fn) -> (T, Int)', summaryRu: 'Повторяет step_fn до стабилизации; возвращает (итог, число_шагов).' },
  { name: 'repeat', kind: 'fn', signature: 'repeat(val, n) | repeat(seed, fn, n)', summaryRu: 'Повторяет значение n раз в список либо применяет функцию n раз.' },
  { name: 'abs', kind: 'fn', signature: 'abs(x) -> Int | Float | List<...>', summaryRu: 'Модуль числа или поэлементный модуль списка чисел.' },
  { name: 'min', kind: 'fn', signature: 'min(a, b, ...) | min(xs, [key=...])', summaryRu: 'Минимум из аргументов или минимальный элемент списка.' },
  { name: 'max', kind: 'fn', signature: 'max(a, b, ...) | max(xs, [key=...])', summaryRu: 'Максимум из аргументов или максимальный элемент списка.' },
  { name: 'clamp', kind: 'fn', signature: 'clamp(x, lo, hi) -> Int | Float', summaryRu: 'Ограничивает число x диапазоном [lo, hi].' },
  { name: 'sign', kind: 'fn', signature: 'sign(x) -> Int | List<Int>', summaryRu: 'Знак числа (-1, 0, 1) или поэлементно для списка.' },
  { name: 'sqrt', kind: 'fn', signature: 'sqrt(x) -> Float | List<Float>', summaryRu: 'Квадратный корень числа (Float) или списка чисел.' },
  { name: 'isqrt', kind: 'fn', signature: 'isqrt(n) -> Int', summaryRu: 'Целочисленный квадратный корень ⌊√n⌋.' },
  { name: 'floor', kind: 'fn', signature: 'floor(x) -> Int | List<Int>', summaryRu: 'Округление вниз до целого.' },
  { name: 'ceil', kind: 'fn', signature: 'ceil(x) -> Int | List<Int>', summaryRu: 'Округление вверх до целого.' },
  { name: 'round', kind: 'fn', signature: 'round(x) -> Int | List<Int>', summaryRu: 'Округление до ближайшего целого.' },
  { name: 'divmod', kind: 'fn', signature: 'divmod(a, b) -> (Int, Int)', summaryRu: 'Пара (частное, остаток) от целочисленного деления a на b.' },
  { name: 'crt', kind: 'fn', signature: 'crt(r1, m1, r2, m2) -> (Int, Int)?', summaryRu: 'Китайская теорема об остатках: объединяет два сравнения (или null).' },
  { name: 'gcd', kind: 'fn', signature: 'gcd(a, b) -> Int', summaryRu: 'Наибольший общий делитель.' },
  { name: 'lcm', kind: 'fn', signature: 'lcm(xs) -> Int', summaryRu: 'Наименьшее общее кратное списка целых чисел.' },
  { name: 'mod_pow', kind: 'fn', signature: 'mod_pow(base, exp, mod) -> Int', summaryRu: 'Быстрое возведение в степень по модулю.' },
  { name: 'mod_inv', kind: 'fn', signature: 'mod_inv(a, mod) -> Int?', summaryRu: 'Обратный элемент по модулю (или null, если gcd(a, mod) != 1).' },
  { name: 'choose', kind: 'fn', signature: 'choose(n, k) -> Int', summaryRu: 'Биномиальный коэффициент C(n, k).' },
  { name: 'factorial', kind: 'fn', signature: 'factorial(n) -> Int', summaryRu: 'Факториал n!.' },
  { name: 'digits', kind: 'fn', signature: 'digits(n, [base=10]) -> List<Int>', summaryRu: 'Список цифр числа n в системе счисления base.' },
  { name: 'from_digits', kind: 'fn', signature: 'from_digits(ds, [base=10]) -> Int', summaryRu: 'Собирает целое число из списка цифр ds по основанию base.' },
  { name: 'shoelace', kind: 'fn', signature: 'shoelace(poly) -> Float', summaryRu: 'Площадь многоугольника по вершинам (x, y).' },
  { name: 'shoelace2', kind: 'fn', signature: 'shoelace2(poly) -> Int', summaryRu: 'Удвоенная точная площадь многоугольника (2A) по вершинам (x, y).' },
  { name: 'in_rect', kind: 'fn', signature: 'in_rect(target, a, b, [border=true]) -> Bool', summaryRu: 'Проверяет попадание точки (x, y), списка/множества точек или RectIndex в прямоугольник (a, b) (border=false — без границ); в циклах автоматически строит 2D префиксные суммы.' },
  { name: 'count_in_rect', kind: 'fn', signature: 'count_in_rect(target, a, b, [border=true]) -> Int', summaryRu: 'Считает число точек из target (точка, List, Set или RectIndex) в прямоугольнике с углами a и b (border=false — без границ).' },
  { name: 'RectIndex', kind: 'fn', signature: 'RectIndex(pts) -> RectIndex', summaryRu: 'Строит предвычисленный 2D-индекс префиксных сумм со сжатием координат для быстрых запросов по прямоугольникам.' },
  { name: 'extrapolate', kind: 'fn', signature: 'extrapolate(seq, idx) -> Float', summaryRu: 'Полиномиальная экстраполяция последовательности в точку idx.' },
  { name: 'solve', kind: 'fn', signature: 'solve(matrix, rhs) -> List<Float>?', summaryRu: 'Решение системы линейных уравнений A·x = b (float64; проверяйте при >= 10¹³).' },

  // Sequences, Frequencies & Combinatorics
  { name: 'sum', kind: 'fn', signature: 'sum(xs) -> Int | Float', summaryRu: 'Сумма элементов последовательности.' },
  { name: 'prod', kind: 'fn', signature: 'prod(xs) -> Int | Float', summaryRu: 'Произведение элементов последовательности.' },
  { name: 'mean', kind: 'fn', signature: 'mean(xs) -> Float', summaryRu: 'Среднее арифметическое числового списка.' },
  { name: 'median', kind: 'fn', signature: 'median(xs) -> Int | Float', summaryRu: 'Медиана числового списка.' },
  { name: 'cumsum', kind: 'fn', signature: 'cumsum(xs) -> List<Int | Float>', summaryRu: 'Префиксные суммы числового списка.' },
  { name: 'diff', kind: 'fn', signature: 'diff(xs) -> List<Int | Float>', summaryRu: 'Разности соседних элементов xs[i+1] - xs[i].' },
  { name: 'all', kind: 'fn', signature: 'all(xs) -> Bool', summaryRu: 'Истинно, если все элементы булева списка истинны.' },
  { name: 'any', kind: 'fn', signature: 'any(xs) -> Bool', summaryRu: 'Истинно, если хотя бы один элемент булева списка истинен.' },
  { name: 'find', kind: 'fn', signature: 'find(mask) -> List<Int>', summaryRu: 'Индексы всех истинных элементов в булевом списке (маске).' },
  { name: 'count', kind: 'fn', signature: 'count(cond for x in xs) | count(xs, pred) -> Int', summaryRu: 'Подсчитывает число истинных элементов.' },
  { name: 'count_by', kind: 'fn', signature: 'count_by(xs) -> Dict<T, Int>', summaryRu: 'Словарь частот элементов списка.' },
  { name: 'group_by', kind: 'fn', signature: 'group_by(xs, key_fn) -> Dict<K, List<T>>', summaryRu: 'Группирует элементы списка в словарь по ключу key_fn(x).' },
  { name: 'most_common', kind: 'fn', signature: 'most_common(xs_or_dict, [k]) -> List<(T, Int)>', summaryRu: 'Самые частые элементы списка или словаря счётчиков.' },
  { name: 'least_common', kind: 'fn', signature: 'least_common(xs_or_dict, [k]) -> List<(T, Int)>', summaryRu: 'Самые редкие элементы списка или словаря счётчиков.' },
  { name: 'sorted', kind: 'fn', signature: 'sorted(xs, [key=...], [reverse=true], [first=k]) -> List<T>', summaryRu: 'Возвращает отсортированную копию списка.' },
  { name: 'sorted!', kind: 'fn', signature: 'sorted!(xs, [key=...], [reverse=true], [first=k]) -> Unit', summaryRu: 'Сортирует список xs на месте.' },
  { name: 'reversed', kind: 'fn', signature: 'reversed(xs_or_str) -> List<T> | Str', summaryRu: 'Возвращает перевёрнутую копию списка или строки.' },
  { name: 'unique', kind: 'fn', signature: 'unique(xs) -> List<T>', summaryRu: 'Уникальные элементы с сохранением порядка.' },
  { name: 'zip', kind: 'fn', signature: 'zip(a, b, ...) -> List<(A, B, ...)>', summaryRu: 'Объединяет 2–4 списка поэлементно в список кортежей.' },
  { name: 'enumerate', kind: 'fn', signature: 'enumerate(xs) -> List<(Int, T)>', summaryRu: 'Список пар (индекс, элемент).' },
  { name: 'transpose', kind: 'fn', signature: 'transpose(matrix) -> List<List<T>>', summaryRu: 'Транспонирует список списков (строки ↔ столбцы).' },
  { name: 'flatten', kind: 'fn', signature: 'flatten(xss) -> List<T>', summaryRu: 'Склеивает список списков на один уровень.' },
  { name: 'rle', kind: 'fn', signature: 'rle(xs) -> List<(T, Int)>', summaryRu: 'Сжатие повторов подряд в пары (элемент, количество).' },
  { name: 'pairs', kind: 'fn', signature: 'pairs(xs) -> List<(T, T)>', summaryRu: 'Соседние скользящие пары (xs[i], xs[i+1]).' },
  { name: 'triples', kind: 'fn', signature: 'triples(xs) -> List<(T, T, T)>', summaryRu: 'Соседние скользящие тройки.' },
  { name: 'windows', kind: 'fn', signature: 'windows(xs, k) -> List<List<T>>', summaryRu: 'Все скользящие окна длины k.' },
  { name: 'chunks', kind: 'fn', signature: 'chunks(xs, k) -> List<List<T>>', summaryRu: 'Неперекрывающиеся куски списка длины k.' },
  { name: 'take', kind: 'fn', signature: 'take(xs, n) -> List<T>', summaryRu: 'Первые n элементов списка.' },
  { name: 'drop', kind: 'fn', signature: 'drop(xs, n) -> List<T>', summaryRu: 'Список без первых n элементов.' },
  { name: 'rotate', kind: 'fn', signature: 'rotate(seq, k, [dir=LEFT]) -> List<T> | Str', summaryRu: 'Циклический сдвиг копии списка или строки на k шагов.' },
  { name: 'rotate!', kind: 'fn', signature: 'rotate!(seq, k, [dir=LEFT]) -> Unit', summaryRu: 'Циклический сдвиг списка или строки на месте.' },
  { name: 'rotate_to', kind: 'fn', signature: 'rotate_to(seq, val, [dir=LEFT]) -> (Seq, Int)', summaryRu: 'Циклический сдвиг копии до элемента val.' },
  { name: 'rotate_to!', kind: 'fn', signature: 'rotate_to!(seq, val, [dir=LEFT]) -> Int', summaryRu: 'Циклический сдвиг на месте до элемента val.' },
  { name: 'roll', kind: 'fn', signature: 'roll(seq, k, [dir=LEFT]) -> List<T> | Str', summaryRu: 'Синоним rotate: циклический сдвиг копии на k шагов.' },
  { name: 'roll!', kind: 'fn', signature: 'roll!(seq, k, [dir=LEFT]) -> Unit', summaryRu: 'Синоним rotate!: циклический сдвиг на месте.' },
  { name: 'roll_to', kind: 'fn', signature: 'roll_to(seq, val, [dir=LEFT]) -> (Seq, Int)', summaryRu: 'Синоним rotate_to: сдвиг копии до элемента val.' },
  { name: 'roll_to!', kind: 'fn', signature: 'roll_to!(seq, val, [dir=LEFT]) -> Int', summaryRu: 'Синоним rotate_to!: сдвиг на месте до элемента val.' },
  { name: 'all_pairs', kind: 'fn', signature: 'all_pairs(xs) -> List<(T, T)>', summaryRu: 'Все неупорядоченные пары (xs[i], xs[j]) при i < j.' },
  { name: 'combinations', kind: 'fn', signature: 'combinations(xs, k) -> List<List<T>>', summaryRu: 'Все сочетания по k элементов без повторений.' },
  { name: 'comb_rep', kind: 'fn', signature: 'comb_rep(xs, k) -> List<List<T>>', summaryRu: 'Все сочетания по k элементов с повторениями.' },
  { name: 'choices', kind: 'fn', signature: 'choices(xs, k) -> List<List<T>>', summaryRu: 'Все размещения длины k с повторениями (декартова степень).' },
  { name: 'permutations', kind: 'fn', signature: 'permutations(xs, [k]) -> List<List<T>>', summaryRu: 'Все перестановки списка (или размещения по k элементов).' },
  { name: 'product', kind: 'fn', signature: 'product(a, b, [c]) -> List<(A, B, ...)>', summaryRu: 'Декартово произведение 2 или 3 списков.' },
  { name: 'subsets', kind: 'fn', signature: 'subsets(xs) -> List<List<T>>', summaryRu: 'Все 2^n подмножеств списка.' },

  // Keywords
  { name: 'const', kind: 'keyword', signature: 'const:', summaryRu: 'Первая секция программы: неизменяемые константы, доступные во всех секциях.' },
  { name: 'common', kind: 'keyword', signature: 'common:', summaryRu: 'Секция общих данных и функций; part1 и part2 получают независимые копии её переменных.' },
  { name: 'part1', kind: 'keyword', signature: 'part1:', summaryRu: 'Секция решения первой части задачи.' },
  { name: 'part2', kind: 'keyword', signature: 'part2:', summaryRu: 'Секция решения второй части задачи.' },
  { name: 'if', kind: 'keyword', signature: 'if cond: ... | stmt if cond | a if cond else b', summaryRu: 'Ветвление, однострочный guard (continue if c) или тернарное выражение (a if c else b).' },
  { name: 'elif', kind: 'keyword', signature: 'elif cond:', summaryRu: 'Дополнительная ветвь «иначе если» в цепочке if (можно также писать else if).' },
  { name: 'else', kind: 'keyword', signature: 'else: ... | a if cond else b', summaryRu: 'Ветвь «иначе» в if или обязательная вторая ветвь тернарного выражения.' },
  { name: 'match', kind: 'keyword', signature: 'match expr: ... | match expr { ... }', summaryRu: 'Сопоставление с образцом (оператор, выражение или бессубъектная функция match { ... }).' },
  { name: 'case', kind: 'keyword', signature: 'case pat [if guard]: ...', summaryRu: 'Ветвь оператора match (в форме с => слово case можно опустить).' },
  { name: 'while', kind: 'keyword', signature: 'while cond:', summaryRu: 'Цикл с предусловием (допускает блок с отступом или один оператор на той же строке).' },
  { name: 'for', kind: 'keyword', signature: 'for pat in iter:', summaryRu: 'Цикл по коллекции, диапазону, словарю или сетке; также генератор во включениях.' },
  { name: 'in', kind: 'keyword', signature: 'for x in xs | x in container', summaryRu: 'Разделитель в цикле for и оператор проверки принадлежности (также not in).' },
  { name: 'fn', kind: 'keyword', signature: 'fn name(params):', summaryRu: 'Объявление функции (блок с отступом или однострочное тело после двоеточия).' },
  { name: 'return', kind: 'keyword', signature: 'return [expr] [if cond]', summaryRu: 'Возвращает значение из функции; пустой return в part1/part2 завершает текущую часть.' },
  { name: 'break', kind: 'keyword', signature: 'break [if cond]', summaryRu: 'Немедленно прерывает ближайший цикл for/while (только внутри цикла).' },
  { name: 'continue', kind: 'keyword', signature: 'continue [if cond]', summaryRu: 'Пропускает остаток текущей итерации и переходит к следующему шагу цикла (сужает null).' },
  { name: 'pass', kind: 'keyword', signature: 'pass [if cond]', summaryRu: 'Пустая заглушка («ничего не делать»): выполнение продолжается со следующей строки.' },
  { name: 'assert', kind: 'keyword', signature: 'assert expr [if cond]', summaryRu: 'Останавливает выполнение с подробным показом значений при ложном условии.' },
  { name: 'and', kind: 'keyword', signature: 'a and b', summaryRu: 'Логическое «И» с коротким замыканием.' },
  { name: 'or', kind: 'keyword', signature: 'a or b', summaryRu: 'Логическое «ИЛИ» с коротким замыканием.' },
  { name: 'not', kind: 'keyword', signature: 'not a | x not in xs', summaryRu: 'Логическое отрицание; также используется в операторе not in.' },
  { name: 'true', kind: 'keyword', signature: 'Bool = true', summaryRu: 'Истинное булево значение.' },
  { name: 'false', kind: 'keyword', signature: 'Bool = false', summaryRu: 'Ложное булево значение.' },
  { name: 'null', kind: 'keyword', signature: 'Opt<T> = null', summaryRu: 'Отсутствующее значение (требует проверки != null, ! или ?? перед использованием).' },

  // Productivity Snippets
  {
    name: 'match-parse',
    kind: 'snippet',
    signature: 'Сниппет разбора строк match + parse',
    summaryRu: 'Вставляет цикл разбора входных строк по шаблонам {int}/{word}.',
    snippet: `for line in input().lines():\n    match line:\n        case parse("{word} {int}", (op, val)):\n            pass\n        case "" => pass`,
  },
  {
    name: 'grid-bfs',
    kind: 'snippet',
    signature: 'Сниппет BFS по Grid',
    summaryRu: 'Создаёт сетку Grid и запускает поиск кратчайшего пути.',
    snippet: `g = Grid(input())\nstart = g.only("S")\ngoal = g.only("E")\nroute = g.path(start, goal, passable=(_, b) => b != "#")\nprint(len(route!) - 1 if route != null else -1)`,
  },
  {
    name: 'memo-dp',
    kind: 'snippet',
    signature: 'Сниппет рекурсивного ДП с memo = {}',
    summaryRu: 'Шаблон функции с мемоизацией через переданный словарь memo.',
    snippet: `fn dp(state, memo):\n    if state in memo:\n        return memo[state]\n    ans = 0\n    memo[state] = ans\n    return ans`,
  },
];

export const BUILTIN_BY_NAME: ReadonlyMap<string, BuiltinDoc> = new Map(
  AOCLANG_BUILTINS.map((doc) => [doc.name, doc]),
);
