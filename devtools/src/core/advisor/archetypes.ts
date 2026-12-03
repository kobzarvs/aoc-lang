import type {
  AlgoRecommendation,
  ArchetypeId,
  InputShape,
  PurifiedBrief,
  RawPuzzleSnapshot,
} from '../domain/schemas';
import type { IAlgorithmAdvisor } from '../ports';
import { computeInputShape } from './inputShape';

interface ArchetypeDefinition {
  id: ArchetypeId;
  titleRu: string;
  summaryRu: string;
  complexity: string;
  aoclangCalls: string[];
  part2TrapWarningRu: string;
  templateIds: string[];
  exampleDays: string[];
  score: (ctx: ScoringContext) => { pts: number; reasons: string[] };
}

interface ScoringContext {
  fullText: string;
  codeText: string;
  questionText: string;
  shape?: InputShape;
  hasPart2: boolean;
}

function testWeighted(ctx: ScoringContext, re: RegExp, basePts: number): number {
  let pts = 0;
  if (re.test(ctx.fullText)) pts += basePts;
  if (re.test(ctx.codeText)) pts += Math.round(basePts * 0.5);
  if (re.test(ctx.questionText)) pts += Math.round(basePts * 0.7);
  return pts;
}

const ARCHETYPES: ArchetypeDefinition[] = [
  {
    id: 'grid-bfs-regions',
    titleRu: 'BFS по 2D-сетке, заливка и связные области',
    summaryRu:
      'Кратчайший невзвешенный путь, поиск компонент связности, подсчёт площади, периметра и числа сторон областей на сетке.',
    complexity: 'O(W · H)',
    aoclangCalls: ['Grid(input())', 'g.bfs', 'g.bfs_multi', 'g.path', 'g.regions', 'DIRS4'],
    part2TrapWarningRu:
      'В Part 2 периметр часто меняется на число сторон (считайте углы!), один старт — на мультистарт g.bfs_multi, а движущиеся препятствия — на состояние (x, y, t).',
    templateIds: ['tour-maze', 'ex-y2020d03'],
    exampleDays: ['2022/12', '2024/12', '2024/18'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (ctx.shape?.isRectangularGrid && !ctx.shape.isDigitGrid) {
        pts += 26;
        reasons.push(`Прямоугольная сетка ${ctx.shape.gridWidth}×${ctx.shape.gridHeight}`);
      }
      if (ctx.shape?.gridCharset && /[SE#.]/.test(ctx.shape.gridCharset)) {
        pts += 12;
        reasons.push(`Символы карты: ${ctx.shape.gridCharset}`);
      }
      const lex = testWeighted(
        ctx,
        /\b(fewest steps|shortest path|orthogonally|region|regions|perimeter|sides|flood|maze|corrupt|falling bytes|walkable|garden plots)\b/i,
        24,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Маркеры пути/областей на сетке');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'state-dijkstra-astar',
    titleRu: 'Дейкстра / A* по расширенному состоянию',
    summaryRu:
      'Взвешенный кратчайший путь с ценой поворота, ограничением прямой серии шагов или состоянием (клетка, направление, время).',
    complexity: 'O(V · log V)',
    aoclangCalls: ['dijkstra_path', 'dijkstra_best', 'astar', 'turn_left', 'turn_right', 'manhattan'],
    part2TrapWarningRu:
      'Не кладите в visited только (x, y) — включайте (pos, dir, run) или (x, y, t % period)! Для объединения всех клеток на всех оптимальных путях берите dijkstra_best.',
    templateIds: ['tpl-state-dijkstra', 'algo-dijkstra', 'algo-astar'],
    exampleDays: ['2021/15', '2022/24', '2023/17', '2024/16'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (ctx.shape?.isDigitGrid) {
        pts += 32;
        reasons.push(`Цифровая весовая сетка ${ctx.shape.gridWidth}×${ctx.shape.gridHeight}`);
      } else if (ctx.shape?.isRectangularGrid) {
        pts += 12;
      }
      const lex = testWeighted(
        ctx,
        /\b(lowest total|lowest score|heat loss|minimum cost|turn 90 degrees|1000 points|clockwise|at most three blocks|blizzard|best paths|weighted)\b/i,
        30,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Взвешенный поиск / штрафы за повороты');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'dag-topo-paths',
    titleRu: 'Топосортировка и подсчёт путей в DAG',
    summaryRu:
      'Задачи на порядок зависимостей, проверку корректности обновлений и подсчёт числа маршрутов в направленном ациклическом графе.',
    complexity: 'O(V + E)',
    aoclangCalls: ['digraph', 'toposort', 'count_paths'],
    part2TrapWarningRu:
      'Не перебирайте пути DFS-ом в Part 2 (экспоненциальный взрыв как в 2025/11) — считайте count_paths и перемножайте сегменты через обязательные узлы!',
    templateIds: ['algo-dag'],
    exampleDays: ['2018/07', '2024/05', '2025/11'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (
        !ctx.shape?.isRectangularGrid &&
        ctx.shape?.delimiterSignature.some((d) => d === '->' || d === ': ' || d === '|')
      ) {
        pts += 22;
        reasons.push('Список рёбер / правил зависимостей');
      }
      const lex = testWeighted(
        ctx,
        /\b(must be finished before|how many different paths|directed|precede|topological|page ordering|dependency|dependencies|out of order)\b/i,
        28,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Маркеры порядка зависимостей / путей в DAG');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'graph-clique-mincut-dsu',
    titleRu: 'Компоненты графа: DSU / Крускал, клики и Min-Cut',
    summaryRu:
      'Объединение ближайших вершин через DSU, поиск максимальной клики (Брон–Кербош) или разрез графа по минимальному числу рёбер.',
    complexity: 'O(E log E) / O(k · (V + E))',
    aoclangCalls: ['graph', 'max_clique', 'bfs', 'path', 'components'],
    part2TrapWarningRu:
      'В 2024/23 Part 2 вместо перебора троек берите встроенную max_clique(adj); для 3-рёберного разреза (2023/25) хватает 3 увеличивающих путей через path().',
    templateIds: ['tpl-dsu-kruskal', 'tpl-unit-mincut'],
    exampleDays: ['2023/25', '2024/23', '2025/08'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (
        !ctx.shape?.isRectangularGrid &&
        (ctx.shape?.delimiterSignature.includes(': ') || ctx.shape?.avgIntsPerLine === 3)
      ) {
        pts += 18;
        reasons.push('Смежность узлов или 3D-координаты');
      }
      const lex = testWeighted(
        ctx,
        /\b(three wires|disconnect|two separate groups|interconnected|lan party|largest set of computers|closest pairs|junction boxes|circuit|circuits)\b/i,
        34,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Маркеры клик, компонент или разреза графа');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'intervals-1d-bsearch',
    titleRu: 'Алгебра 1D-интервалов и бинарный поиск по ответу',
    summaryRu:
      'Слияние и вычитание полуоткрытых отрезков [lo, hi), проверка покрытия без развёртки в множество, монотонный бинарный поиск.',
    complexity: 'O(N log N)',
    aoclangCalls: ['merge_intervals', 'subtract_intervals', 'covered_len', 'bsearch'],
    part2TrapWarningRu:
      'Никогда не разворачивайте диапазоны a..b в set при числах >= 10^6 — переводите в полуоткрытые [lo, hi + 1) и применяйте merge_intervals / bsearch.',
    templateIds: ['algo-intervals'],
    exampleDays: ['2022/15', '2023/05', '2024/18', '2025/05'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (ctx.shape?.delimiterSignature.includes('..') || (ctx.shape?.maxAbsInt ?? 0) >= 1_000_000) {
        pts += 22;
        reasons.push('Диапазоны или крупные целочисленные границы');
      }
      const lex = testWeighted(
        ctx,
        /\b(ranges|range of|inclusive|overlap|overlapping|cannot contain|beacon|sensor|seed-to-soil|fresh ingredient|first byte|minimum fuel)\b/i,
        28,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Операции над интервалами / пороговый поиск');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'hyperbox-nd-split',
    titleRu: 'Нарезка 3D/4D гиперпрямоугольников (AABB)',
    summaryRu:
      'Непересекающееся разбиение 3D-кубоидов (on/off) и ветвление 4D-диапазонов [1..4000]^4 по дереву условий без перебора точек.',
    complexity: 'O(N · B)',
    aoclangCalls: ['min', 'max', 'sum', 'match + parse'],
    part2TrapWarningRu:
      'Плотный 3D-массив работает только для -50..50; в Part 2 режьте существующие параллелепипеды на непересекающиеся пластины по каждой оси.',
    templateIds: ['tpl-cuboid-split'],
    exampleDays: ['2021/22', '2023/19'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (
        ctx.shape?.delimiterSignature.includes('..') &&
        ctx.shape?.delimiterSignature.includes('=')
      ) {
        pts += 30;
        reasons.push('Формат осей x=..y=..z=.. или правил ветвления');
      }
      const lex = testWeighted(
        ctx,
        /\b(cuboid|cuboids|reboot|on x=|combinations of ratings|1 to 4000|workflow|workflows|accepted|x,m,a,s)\b/i,
        36,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('3D-кубоиды или 4D-диапазоны рейтингов');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'coord-compress-polygon',
    titleRu: 'Площадь многоугольника (Гаусс + Пик) и сжатие координат',
    summaryRu:
      'Точное вычисление площади и числа целых точек внутри контура через shoelace2 + теорему Пика или сжатие больших 2D-координат.',
    complexity: 'O(N log N)',
    aoclangCalls: ['shoelace2', 'unique', 'bsearch', 'bfs'],
    part2TrapWarningRu:
      'Заливка на сетке умирает при длинах 10^7: переходите на (shoelace2(poly) + perimeter) / 2 + 1 или сжимайте уникальные xs/ys через unique + bsearch.',
    templateIds: ['tpl-coord-compress', 'algo-math'],
    exampleDays: ['2023/10', '2023/18', '2025/09'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (!ctx.shape?.isRectangularGrid && (ctx.shape?.maxAbsInt ?? 0) >= 10_000) {
        pts += 16;
        reasons.push(`Крупные координаты (до ${ctx.shape?.maxAbsInt})`);
      }
      const lex = testWeighted(
        ctx,
        /\b(lagoon|trench|cubic meters|largest rectangle|polygon|red tiles|green tiles|inside the loop|enclosed by the loop|dig plan)\b/i,
        34,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Контур, площадь многоугольника или внутренние клетки');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'dp-memo-multiset',
    titleRu: 'ДП с мемоизацией и счётчики частот (мультимножество)',
    summaryRu:
      'Подсчёт числа способов разбиения строк/шаблонов через рекурсию с dict-кэшем memo или эволюция гистограммы состояний по шагам.',
    complexity: 'O(States · Transitions)',
    aoclangCalls: ['memo = {}', 'count', 'sum', 'repeat'],
    part2TrapWarningRu:
      'Явное моделирование списка/строки взрывается на 40–75 итерациях или 5× развёртке: передавайте изменяемый словарь memo = {} в fn dp(..., memo) или храните частоты.',
    templateIds: ['tpl-dp-memo', 'ex-y2021d06'],
    exampleDays: ['2021/06', '2021/21', '2023/12', '2024/11', '2024/19', '2024/21'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if ((ctx.shape?.blockCount ?? 0) >= 2 && !ctx.shape?.isRectangularGrid) {
        pts += 14;
        reasons.push('Двухсекционный ввод (паттерны + цели)');
      }
      const lex = testWeighted(
        ctx,
        /\b(arrangements|possible ways|different ways|how many ways|blink|stones|lanternfish|towel|towels|directional keypad|polymer|damaged springs|timelines)\b/i,
        32,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Подсчёт вариантов / экспоненциальный рост шагов');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'sim-cycle-glider',
    titleRu: 'Детекция цикла, прыжок на 10⁹ шагов и LCM периодов',
    summaryRu:
      'Поиск предпериода μ и периода λ через cycle(), сдвиг планера, LCM независимых подциклов или стабилизация до fixpoint().',
    complexity: 'O(μ + λ)',
    aoclangCalls: ['cycle', 'fixpoint', 'repeat', 'lcm', 'extrapolate'],
    part2TrapWarningRu:
      'Определите тип периодичности: общий хэш состояния (cycle), сдвиг паттерна на +delta, независимые циклы осей/счётчиков (lcm) или квадратичный рост (extrapolate).',
    templateIds: ['algo-cycles'],
    exampleDays: ['2018/12', '2019/12', '2022/17', '2023/08', '2023/14', '2023/20', '2023/21'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (/\b(?:1000000000|1,000,000,000|1000000000000|50000000000|26501365)\b/.test(ctx.fullText)) {
        pts += 44;
        reasons.push('Гигантское число итераций (10⁷–10¹²)');
      }
      const lex = testWeighted(
        ctx,
        /\b(spin cycle|generations|repeats|billion|trillion|pulses|flip-flop|conjunction|steady state|stabilizes)\b/i,
        28,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Симуляция до цикла / стабилизации');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'vm-assembly-circuit',
    titleRu: 'Виртуальная машина, байткод и разбор логических схем',
    summaryRu:
      'Интерпретация опкодов и регистров, детекция зацикливания PC, побитовый обратный перебор (3 бита за шаг) и диагностика сумматоров.',
    complexity: 'O(Steps) / O(Bits)',
    aoclangCalls: ['match + parse', '<<', '>>', '^', '&', '|'],
    part2TrapWarningRu:
      'Part 2 почти никогда не решается полным перебором Register A: проверьте сдвиг по 3 бита ((a << 3) | d в 2024/17) или структуру XOR/AND/OR сумматора (2024/24).',
    templateIds: ['tpl-vm-interp', 'tour-parse'],
    exampleDays: ['2019/02..23', '2020/08', '2021/24', '2024/17', '2024/24'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (ctx.shape?.isSingleLineCsvInts) {
        pts += 26;
        reasons.push('Однострочная CSV-программа опкодов');
      }
      const lex = testWeighted(
        ctx,
        /\b(opcode|opcodes|register [abc]|instruction pointer|halts?|outputs a copy of itself|swapped wires|xor gate|and gate|or gate|intcode|accumulator|jmp|nop)\b/i,
        36,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Опкоды, регистры или логические вентили');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'math-crt-linear',
    titleRu: 'Теория чисел (КТО / НОК), СЛАУ и экстраполяция',
    summaryRu:
      'Синхронизация по модулю (crt), решение систем линейных уравнений (Крамер / solve) и полиномиальное продолжение рядов (extrapolate).',
    complexity: 'O(N) / O(K³)',
    aoclangCalls: ['crt', 'lcm', 'gcd', 'mod_pow', 'solve', 'extrapolate'],
    part2TrapWarningRu:
      'На масштабе 10¹³ (как в 2024/13) solve() на float64 может потерять точность — проверяйте целое решение обратной подстановкой или точной формулой Крамера в Int!',
    templateIds: ['algo-math'],
    exampleDays: ['2020/13', '2023/09', '2023/24', '2024/13'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (ctx.shape?.delimiterSignature.includes('@')) {
        pts += 25;
        reasons.push('Формат траекторий pos @ vel');
      }
      const lex = testWeighted(
        ctx,
        /\b(earliest timestamp|bus id|button a|button b|prize|claw|tokens|hailstones|collide|next value in|extrapolated|quadratic|race|millimeters per millisecond|record distance)\b/i,
        30,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Уравнения, модульная арифметика или экстраполяция');
      }
      return { pts, reasons };
    },
  },
  {
    id: 'sparse-vec-comb',
    titleRu: 'Разреженные векторы 2D/Hex, частоты и комбинаторика',
    summaryRu:
      'Хранение активных точек в set с поворотом вектора (-dy, dx), скользящие окна, частоты most_common / least_common и перебор пар/сочетаний.',
    complexity: 'O(N²) / O(N log N)',
    aoclangCalls: ['set', 'all_pairs', 'combinations', 'most_common', 'least_common', 'rotate_to!', 'pairs'],
    part2TrapWarningRu:
      'Для поиска квадратов/фигур на решётке не делайте O(N⁴) по четвёркам: фиксируйте пару (a, b) и проверяйте 2 оставшиеся вершины через (-dy, dx) в set за O(1)!',
    templateIds: ['tpl-sparse-vec2d', 'algo-comb', 'tour-depths', 'tour-octave', 'ex-y2022d01'],
    exampleDays: ['2020/01', '2020/24', '2021/01', '2026/01', '2026/02', '2026/03'],
    score: (ctx) => {
      let pts = 0;
      const reasons: string[] = [];
      if (ctx.shape?.isRectangularGrid && ctx.shape.gridCharset === '#.') {
        pts += 22;
        reasons.push('Бинарная разреженная сетка из # и .');
      }
      const lex = testWeighted(
        ctx,
        /\b(squares?|four (?:trees|points|corners)|rotated|tilted|most common|least common|frequency|hex|pairs|combinations|permutations|sliding window|color|program|distance between)\b/i,
        24,
      );
      if (lex > 0) {
        pts += lex;
        reasons.push('Векторная геометрия, частоты или комбинаторика');
      }
      return { pts, reasons };
    },
  },
];

export class OfflineAlgorithmAdvisor implements IAlgorithmAdvisor {
  computeInputShape(text: string, source: 'example' | 'personal' = 'example'): InputShape {
    return computeInputShape(text, source);
  }

  recommend(
    snapshot: RawPuzzleSnapshot,
    brief: PurifiedBrief,
    inputShape?: InputShape,
  ): AlgoRecommendation[] {
    const parser = new DOMParser();
    let fullText = `${snapshot.title}\n`;
    let codeText = '';
    let questionText = '';

    for (const part of snapshot.parts) {
      const doc = parser.parseFromString(`<article>${part.html}</article>`, 'text/html');
      fullText += `\n${doc.body.textContent ?? ''}`;
      for (const codeEl of Array.from(doc.querySelectorAll('code'))) {
        if (codeEl.closest('pre')) continue;
        codeText += ` ${codeEl.textContent ?? ''}`;
      }
    }
    for (const pb of brief.parts) {
      if (pb.questionBlock) {
        questionText += ` ${pb.questionBlock.text}`;
      }
    }

    const effectiveShape =
      inputShape ??
      (brief.primaryExampleInput ? computeInputShape(brief.primaryExampleInput, 'example') : undefined);

    const ctx: ScoringContext = {
      fullText,
      codeText,
      questionText,
      shape: effectiveShape,
      hasPart2: snapshot.parts.length >= 2,
    };

    const scored = ARCHETYPES.map((arch) => {
      const { pts, reasons } = arch.score(ctx);
      return { arch, pts, reasons };
    })
      .filter((item) => item.pts >= 18)
      .sort((a, b) => b.pts - a.pts);

    const top = scored.slice(0, 3);
    if (top.length === 0) {
      // Safe general fallback so the advisor card is always useful even on pure story pages
      const fallbackArch = ARCHETYPES[ARCHETYPES.length - 1]!;
      return [
        {
          archetypeId: fallbackArch.id,
          titleRu: fallbackArch.titleRu,
          summaryRu: fallbackArch.summaryRu,
          confidence: 0.35,
          whyMatchedRu: ['Базовый универсальный шаблон разбора и агрегации'],
          complexity: fallbackArch.complexity,
          aoclangCalls: fallbackArch.aoclangCalls,
          part2TrapWarningRu: fallbackArch.part2TrapWarningRu,
          templateIds: fallbackArch.templateIds,
          exampleDays: fallbackArch.exampleDays,
        },
      ];
    }

    return top.map(({ arch, pts, reasons }) => ({
      archetypeId: arch.id,
      titleRu: arch.titleRu,
      summaryRu: arch.summaryRu,
      confidence: Math.min(0.98, Math.max(0.25, Number((pts / 85).toFixed(2)))),
      whyMatchedRu: reasons.length > 0 ? reasons : ['Совпадение по структуре условия'],
      complexity: arch.complexity,
      aoclangCalls: arch.aoclangCalls,
      part2TrapWarningRu: arch.part2TrapWarningRu,
      templateIds: arch.templateIds,
      exampleDays: arch.exampleDays,
    }));
  }
}
