import type {
  AnswerSubmitResult,
  AvailableDay,
  AvailableYear,
  PuzzleStarState,
  RawPuzzleSnapshot,
} from '../core/domain/schemas';
import {
  DomPuzzleExtractor,
  getMaxDaysForYear,
  getMaxStarsForYear,
} from '../core/extractor/domExtractor';
import type { IAocPageClient } from '../core/ports';

export interface MockScenario {
  id: string;
  label: string;
  url: string;
  html: string;
  personalInput: string;
}

export const MOCK_SCENARIOS: MockScenario[] = [
  {
    id: '2026-day3',
    label: '2026 · Day 3 (0★ · Решётка квадратов)',
    url: 'https://adventofcode.com/2026/day/3',
    html: `<!doctype html><html><body>
      <header>
        <h1 class="title-event"><span class="title-event-wrap">{'year':</span><a href="/2026">2026</a><span class="title-event-wrap">}</span></h1>
        <div class="user">Player <a class="supporter-badge">(AoC++)</a> <span class="star-count">4*</span></div>
      </header>
      <main>
        <article class="day-desc">
          <h2>--- Day 3: Foggy Forest ---</h2>
          <p>After walking out of the snowy train yard, the Elves lead you into a dense winter forest wrapped in glittering fog.</p>
          <p>Everyone keeps joking about their compasses spinning in circles while Santa waves from a distant wooden sleigh.</p>
          <p>To orient the expedition, your puzzle input is a two-dimensional grid where <code>#</code> marks a tall pine tree and <code>.</code> marks empty clearing.</p>
          <p>In Part One, count all axis-aligned squares whose four corners are occupied by <code>#</code> trees.</p>
          <p>For example, each of these small maps contains one square:</p>
          <pre><code>.<em>#</em>.<em>#</em>.
.....
.<em>#</em>.<em>#</em>.</code></pre>
          <pre><code><em>#</em>..<em>#</em>
....
....
<em>#</em>..<em>#</em></code></pre>
          <p>This tilted-only map contains <code><em>0</em></code> axis-aligned squares:</p>
          <pre><code>..#..
#....
....#
.#...
.....</code></pre>
          <p>This denser clearing contains <code><em>5</em></code> axis-aligned squares:</p>
          <pre><code>###
###
###</code></pre>
          <p>How many axis-aligned squares formed by four <code>#</code> coordinates exist in your puzzle input?</p>
        </article>
        <p>To begin, <a href="3/input" target="_blank">get your puzzle input</a>.</p>
        <form method="post" action="3/answer">
          <input type="hidden" name="level" value="1" />
          <p>Answer: <input type="text" name="answer" autocomplete="off" /> <input type="submit" value="[Submit]" /></p>
        </form>
      </main>
    </body></html>`,
    personalInput: `#.#.#\n..#..\n#.#.#\n..#..\n#.#.#\n`,
  },
  {
    id: '2023-day6',
    label: '2023 · Day 6 (1★ · Part 2 активна)',
    url: 'https://adventofcode.com/2023/day/6',
    html: `<!doctype html><html><body>
      <header>
        <h1 class="title-event"><span class="title-event-wrap">0x0000|</span><a href="/2023">2023</a></h1>
        <div class="user">Player <span class="star-count">18*</span></div>
      </header>
      <main>
        <article class="day-desc">
          <h2>--- Day 6: Boat Sprint ---</h2>
          <p>The ferry drifts quietly toward the island dock while an Elf hands you a folded paper schedule.</p>
          <p>Each boat starts at a speed of <em>zero millimeters per millisecond</em>. For each whole millisecond you hold the button, speed increases by <em>one millimeter per millisecond</em>.</p>
          <p>Your puzzle input lists race durations and record distances. For example:</p>
          <pre><code>Time:      7  15   30
Distance:  9  40  200</code></pre>
          <p>The numbers of ways to beat the record in each race are <code><em>4</em></code>, <code><em>8</em></code>, and <code><em>9</em></code>; multiplying them gives <code><em>288</em></code>.</p>
          <p><em>What is the product of the number of ways you can beat the record in each race?</em></p>
        </article>
        <p>Your puzzle answer was <code>2269432</code>.</p>
        <p class="day-success">The first half of this puzzle is complete! It provides one gold star: *</p>
        <article class="day-desc">
          <h2 id="part2">--- Part Two ---</h2>
          <p>The Elf squints at the paper and realizes the kerning was completely wrong.</p>
          <p>Ignore the spaces between numbers on each line so there is only one long race. In the above example, this gives time <code>71530</code> and distance <code>940200</code>, yielding <code><em>71503</em></code> ways to win.</p>
          <p><em>How many ways can you beat the record in this one much longer race?</em></p>
        </article>
        <form method="post" action="6/answer">
          <input type="hidden" name="level" value="2" />
          <p>Answer: <input type="text" name="answer" autocomplete="off" /> <input type="submit" value="[Submit]" /></p>
        </form>
        <p>Although it hasn't changed, you can still <a href="6/input" target="_blank">get your puzzle input</a>.</p>
      </main>
    </body></html>`,
    personalInput: `Time:        44     89     96     91\nDistance:   277   1136   1890   1768\n`,
  },
  {
    id: '2026-day1',
    label: '2026 · Day 1 (2★ · Решено)',
    url: 'https://adventofcode.com/2026/day/1',
    html: `<!doctype html><html><body>
      <header>
        <h1 class="title-event"><span class="title-event-wrap">λy.</span><a href="/2026">2026</a></h1>
        <div class="user">Player <span class="star-count">4*</span></div>
      </header>
      <main>
        <article class="day-desc">
          <h2>--- Day 1: Dusty Shed ---</h2>
          <p>Collect stars by helping Santa solve puzzles before December 12th.</p>
          <p>Inside the dusty shed behind the workshop, an Elf spills a crate of numbered tags across the floor.</p>
          <p>Your puzzle input is a list of integers. Find the three most common numbers and compute their product. For example:</p>
          <pre><code>76
57
43
76
57
76
43
99</code></pre>
          <p>The three most frequent numbers are <code><em>76</em></code>, <code><em>57</em></code>, and <code><em>43</em></code>, whose product is <code><em>186276</em></code>.</p>
          <p><em>What is the product of the three most common numbers in your puzzle input?</em></p>
        </article>
        <p>Your puzzle answer was <code>125968030</code>.</p>
        <article class="day-desc">
          <h2 id="part2">--- Part Two ---</h2>
          <p>Now inspect the three least common numbers instead. Using the same example as above, multiplying the three rarest values produces <em><code>242451</code></em>.</p>
          <p><em>What is the product of the three least common numbers?</em></p>
        </article>
        <p>Your puzzle answer was <code>40129375</code>.</p>
        <p class="day-success">Both parts of this puzzle are complete! They provide two gold stars: **</p>
        <p>If you still want to see it, you can <a href="1/input" target="_blank">get your puzzle input</a>.</p>
      </main>
    </body></html>`,
    personalInput: `76\n57\n43\n76\n57\n76\n43\n99\n11\n`,
  },
  {
    id: '2026-day2',
    label: '2026 · Day 2 (1★ · Часть 2 открыта)',
    url: 'https://adventofcode.com/2026/day/2',
    html: `<!doctype html><html><body>
      <header>
        <h1 class="title-event"><span class="title-event-wrap">λy.</span><a href="/2026">2026</a></h1>
        <div class="user">Player <span class="star-count">4*</span></div>
      </header>
      <main>
        <article class="day-desc">
          <h2>--- Day 2: Signal Relay ---</h2>
          <p>Outside the workshop, a string of glowing signal lamps flickers across the frozen courtyard.</p>
          <p>Your puzzle input is a list of calibration readings. Count how many consecutive pairs strictly increase. For example:</p>
          <pre><code>12
15
14
19
23</code></pre>
          <p>In this example, there are <code><em>3</em></code> strictly increasing steps.</p>
          <p><em>How many consecutive pairs strictly increase in your puzzle input?</em></p>
        </article>
        <p>Your puzzle answer was <code>1482</code>.</p>
        <p class="day-success">The first half of this puzzle is complete! It provides one gold star: *</p>
        <article class="day-desc">
          <h2 id="part2">--- Part Two ---</h2>
          <p>Now compare three-reading sliding window sums instead. In the above example, there are <code><em>2</em></code> window increases.</p>
          <p><em>How many sliding window sums are larger than the previous sum?</em></p>
        </article>
        <form method="post" action="2/answer">
          <input type="hidden" name="level" value="2" />
          <p>Answer: <input type="text" name="answer" autocomplete="off" /> <input type="submit" value="[Submit]" /></p>
        </form>
        <p>Although it hasn't changed, you can still <a href="2/input" target="_blank">get your puzzle input</a>.</p>
      </main>
    </body></html>`,
    personalInput: `12\n15\n14\n19\n23\n21\n28\n`,
  },
  {
    id: '2025-day12',
    label: '2025 · Day 12 (2★ · Финал 12-дневной эры)',
    url: 'https://adventofcode.com/2025/day/12',
    html: `<!doctype html><html><body>
      <header>
        <h1 class="title-event"><span class="title-event-wrap">y(</span><a href="/2025">2025</a><span class="title-event-wrap">)</span></h1>
        <div class="user">Player <span class="star-count">24*</span></div>
      </header>
      <main>
        <article class="day-desc">
          <h2>--- Day 12: Holiday Banner ---</h2>
          <p>Snow sparkles across the North Pole courtyard as the final beacon flickers to life.</p>
          <p>Your puzzle input defines region areas and piece counts on a grid. Check how many regions can hold all required <code>3x3</code> packages. For example:</p>
          <pre><code>4x4: 0 0 0 0 2 0
12x5: 1 0 1 0 2 2
12x5: 1 0 1 0 3 2</code></pre>
          <p>In this example, <code><em>2</em></code> regions fit all packages.</p>
          <p><em>How many regions can fit all of the presents listed?</em></p>
        </article>
        <p>Your puzzle answer was <code>495</code>.</p>
        <article class="day-desc">
          <h2 id="part2">--- Part Two ---</h2>
          <p>The Elves finish hanging the garlands and cheer loudly as all twenty-four stars glow over the workshop.</p>
          <p>You have saved Christmas once again!</p>
        </article>
        <form method="post" action="12/answer">
          <input type="hidden" name="level" value="2" />
          <input type="hidden" name="answer" value="0" />
          <p>If you like, you can <input type="submit" value="[Decorate the North Pole Again]" />.</p>
        </form>
        <p class="day-success">Both parts of this puzzle are complete! They provide two gold stars: **</p>
        <p>If you still want to see it, you can <a href="12/input" target="_blank">get your puzzle input</a>.</p>
      </main>
    </body></html>`,
    personalInput: `4x4: 0 0 0 0 2 0\n12x5: 1 0 1 0 2 2\n12x5: 1 0 1 0 3 2\n`,
  },
];

function buildSyntheticDayScenario(year: number, day: number): MockScenario {
  return {
    id: `${year}-day${day}`,
    label: `${year} · Day ${day}`,
    url: `https://adventofcode.com/${year}/day/${day}`,
    html: `<!doctype html><html><body>
      <header>
        <h1 class="title-event"><span class="title-event-wrap">y(</span><a href="/${year}">${year}</a><span class="title-event-wrap">)</span></h1>
        <div class="user">Player <span class="star-count">12*</span></div>
      </header>
      <main>
        <article class="day-desc">
          <h2>--- Day ${day}: North Pole Checkpoint ${day} ---</h2>
          <p>The expedition team checks the winter instruments before departing for the next station.</p>
          <p>Your puzzle input is a list of positive integers. Compute their total sum. For example:</p>
          <pre><code>10
20
12</code></pre>
          <p>The sum of these readings is <code><em>42</em></code>.</p>
          <p><em>What is the sum of all numbers in your puzzle input?</em></p>
        </article>
        <p>To begin, <a href="${day}/input" target="_blank">get your puzzle input</a>.</p>
        <form method="post" action="${day}/answer">
          <input type="hidden" name="level" value="1" />
          <p>Answer: <input type="text" name="answer" autocomplete="off" /> <input type="submit" value="[Submit]" /></p>
        </form>
      </main>
    </body></html>`,
    personalInput: `10\n20\n12\n58\n`,
  };
}

function buildSyntheticCalendarScenario(year: number, days: AvailableDay[]): MockScenario {
  const maxDays = getMaxDaysForYear(year);
  const byDay = new Map(days.map((d) => [d.day, d]));
  const lines: string[] = [];
  for (let d = 1; d <= maxDays; d += 1) {
    const info = byDay.get(d);
    if (info) {
      const cls =
        info.stars === 2
          ? `calendar-day${d} calendar-verycomplete`
          : info.stars === 1
            ? `calendar-day${d} calendar-complete`
            : `calendar-day${d}`;
      const label =
        info.stars === 2
          ? `Day ${d}, two stars`
          : info.stars === 1
            ? `Day ${d}, one star`
            : `Day ${d}`;
      lines.push(`<a aria-label="${label}" href="/${year}/day/${d}" class="${cls}">${d}</a>`);
    } else {
      lines.push(`<span aria-label="Day ${d}" class="calendar-day${d}">${d}</span>`);
    }
  }

  return {
    id: `${year}-calendar`,
    label: `${year} · Календарь`,
    url: `https://adventofcode.com/${year}`,
    html: `<!doctype html><html><body>
      <header>
        <h1 class="title-event"><span class="title-event-wrap">y(</span><a href="/${year}">${year}</a><span class="title-event-wrap">)</span></h1>
        <div class="user">Player <span class="star-count">12*</span></div>
      </header>
      <main>
        <pre class="calendar">${lines.join('\n')}</pre>
      </main>
    </body></html>`,
    personalInput: '',
  };
}

export class MockAocPageClient implements IAocPageClient {
  private readonly extractor = new DomPuzzleExtractor();
  private readonly listeners = new Set<(snapshot: RawPuzzleSnapshot) => void>();
  private currentScenario: MockScenario;
  public lastHighlightedBlockId: string | null = null;
  public lastFilledAnswer: { year: number; day: number; part: 1 | 2; value: string } | null = null;
  public lastSubmittedAnswer: { year: number; day: number; part: 1 | 2; value: string } | null = null;
  public lastNavigatedTarget: { year: number; day: number | null; url: string } | null = null;
  public nextSubmitResponse: AnswerSubmitResult | null = null;

  constructor(initialScenarioId = '2026-day3') {
    this.currentScenario =
      MOCK_SCENARIOS.find((s) => s.id === initialScenarioId) ?? MOCK_SCENARIOS[0]!;
  }

  getScenarioId(): string {
    return this.currentScenario.id;
  }

  getScenarios(): MockScenario[] {
    return MOCK_SCENARIOS;
  }

  selectScenario(scenarioId: string): RawPuzzleSnapshot {
    const found = MOCK_SCENARIOS.find((s) => s.id === scenarioId);
    if (found) {
      this.currentScenario = found;
    }
    const snap = this.buildCurrentSnapshot();
    for (const fn of this.listeners) fn(snap);
    return snap;
  }

  private buildCurrentSnapshot(): RawPuzzleSnapshot {
    const parser = new DOMParser();
    const doc = parser.parseFromString(this.currentScenario.html, 'text/html');
    return this.extractor.extract(doc, this.currentScenario.url, true);
  }

  async getSnapshot(): Promise<RawPuzzleSnapshot> {
    return this.buildCurrentSnapshot();
  }

  async getAvailableYears(): Promise<AvailableYear[]> {
    const knownStars: Record<number, number> = {
      2026: 3,
      2025: 24,
      2024: 50,
      2023: 18,
    };
    const years: AvailableYear[] = [];
    for (let y = 2026; y >= 2015; y -= 1) {
      years.push({
        year: y,
        maxDays: getMaxDaysForYear(y),
        maxStars: getMaxStarsForYear(y),
        stars: knownStars[y] ?? 0,
      });
    }
    return years;
  }

  async getAvailableDays(year: number): Promise<AvailableDay[]> {
    // 2026 simulates live December 3 (only Days 1..3 unlocked); past years have all days unlocked.
    const maxDays = getMaxDaysForYear(year);
    const unlockedCount = year === 2026 ? 3 : maxDays;
    const parser = new DOMParser();

    const scenarioMetaByDay = new Map<number, { stars: PuzzleStarState; title: string }>();
    for (const sc of MOCK_SCENARIOS) {
      const m = new RegExp(`^${year}-day(\\d+)$`).exec(sc.id);
      if (!m) continue;
      const dayNum = Number.parseInt(m[1] ?? '', 10);
      const snap = this.extractor.extract(parser.parseFromString(sc.html, 'text/html'), sc.url);
      scenarioMetaByDay.set(dayNum, { stars: snap.stars, title: snap.title });
    }

    const days: AvailableDay[] = [];
    for (let d = 1; d <= unlockedCount; d += 1) {
      const meta = scenarioMetaByDay.get(d);
      days.push({
        day: d,
        stars: meta?.stars ?? 0,
        title: meta?.title,
      });
    }
    return days;
  }

  async navigateToYear(year: number): Promise<void> {
    const url = `https://adventofcode.com/${year}`;
    this.lastNavigatedTarget = { year, day: null, url };
    const days = await this.getAvailableDays(year);
    this.currentScenario = buildSyntheticCalendarScenario(year, days);
    const snap = this.buildCurrentSnapshot();
    for (const fn of this.listeners) fn(snap);
  }

  async navigateToDay(year: number, day: number): Promise<void> {
    const url = `https://adventofcode.com/${year}/day/${day}`;
    this.lastNavigatedTarget = { year, day, url };
    const matched = MOCK_SCENARIOS.find((s) => s.id === `${year}-day${day}`);
    this.currentScenario = matched ?? buildSyntheticDayScenario(year, day);
    const snap = this.buildCurrentSnapshot();
    for (const fn of this.listeners) fn(snap);
  }

  private personalInputOverride: string | null = null;

  setPersonalInputOverride(text: string | null): void {
    this.personalInputOverride = text;
  }

  async fetchPersonalInput(_userHash: string, year: number, day: number): Promise<string> {
    if (this.personalInputOverride !== null) {
      return this.personalInputOverride;
    }
    const matched = MOCK_SCENARIOS.find((s) => s.id === `${year}-day${day}`);
    return matched?.personalInput ?? this.currentScenario.personalInput;
  }

  async highlightSourceNode(blockId: string | null): Promise<void> {
    this.lastHighlightedBlockId = blockId;
  }

  async fillAnswerInput(
    year: number,
    day: number,
    part: 1 | 2,
    value: string,
  ): Promise<{ ok: boolean; reason?: string }> {
    const snap = this.buildCurrentSnapshot();
    if (snap.year !== year || snap.day !== day) {
      return {
        ok: false,
        reason: `На странице открыт другой день (${snap.year ?? '?'}/day/${snap.day ?? '?'}) вместо ${year}/day/${day}.`,
      };
    }
    if (snap.activeSubmitLevel === null) {
      return { ok: false, reason: 'Обе части уже решены — активного поля ввода на странице нет.' };
    }
    this.lastFilledAnswer = { year, day, part, value };
    return { ok: true };
  }

  async submitAnswer(
    year: number,
    day: number,
    part: 1 | 2,
    value: string,
  ): Promise<AnswerSubmitResult> {
    const snap = this.buildCurrentSnapshot();
    if (snap.year !== year || snap.day !== day) {
      return {
        ok: false,
        verdict: 'unknown',
        message: '',
        reason: `На странице открыт другой день (${snap.year ?? '?'}/day/${snap.day ?? '?'}) вместо ${year}/day/${day} — отправка отменена.`,
      };
    }
    if (snap.activeSubmitLevel === null) {
      return {
        ok: false,
        verdict: 'already-solved',
        message: '',
        reason: 'Обе части уже решены — активной формы отправки нет.',
      };
    }
    if (snap.activeSubmitLevel !== part) {
      return {
        ok: false,
        verdict: 'unknown',
        message: '',
        reason: `На странице открыта форма для Части ${snap.activeSubmitLevel}, а выбрана Часть ${part}.`,
      };
    }
    this.lastSubmittedAnswer = { year, day, part, value };
    if (this.nextSubmitResponse) {
      const custom = this.nextSubmitResponse;
      this.nextSubmitResponse = null;
      return custom;
    }
    return {
      ok: true,
      verdict: 'correct',
      message: "That's the right answer! You are one gold star closer to saving Christmas.",
    };
  }

  onSnapshotChanged(listener: (snapshot: RawPuzzleSnapshot) => void): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  dispose(): void {
    this.listeners.clear();
  }
}
