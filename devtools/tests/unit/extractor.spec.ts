import { describe, expect, it } from 'vitest';
import { MOCK_SCENARIOS } from '@/adapters/mockAocPageClient';
import { DomPuzzleExtractor } from '@/core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '@/core/extractor/testExtractor';

function parseDoc(html: string): Document {
  return new DOMParser().parseFromString(html, 'text/html');
}

describe('DomPuzzleExtractor & DeterministicBriefPurifier', () => {
  const extractor = new DomPuzzleExtractor();
  const purifier = new DeterministicBriefPurifier();

  it('parses 2026/day/3 (0*, 12-day era) and extracts all 4 caption-before-pre test grids', () => {
    const sc = MOCK_SCENARIOS.find((s) => s.id === '2026-day3')!;
    const doc = parseDoc(sc.html);
    const snap = extractor.extract(doc, sc.url, true);

    expect(snap.year).toBe(2026);
    expect(snap.day).toBe(3);
    expect(snap.maxDays).toBe(12);
    expect(snap.isFinalDay).toBe(false);
    expect(snap.stars).toBe(0);
    expect(snap.activeSubmitLevel).toBe(1);
    expect(snap.title).toBe('Foggy Forest');
    expect(doc.querySelector('[data-aoc-block-id="2026-3-p1-b0"]')).not.toBeNull();

    const brief = purifier.purify(snap);
    expect(brief.parts[0]!.hiddenLoreBlocks).toBe(2);
    expect(brief.testCases).toHaveLength(4);
    expect(brief.testCases.map((t) => t.expectedAnswer)).toEqual(['1', '1', '0', '5']);
    // Nested <em> inside <pre><code> must be stripped cleanly while preserving exact coordinates
    expect(brief.testCases[0]!.input).toBe('.#.#.\n.....\n.#.#.');
    expect(brief.testCases[0]!.source).toBe('caption-before-pre');
  });

  it('parses 2023/day/6 (1*, active Part 2 form), keeps zero-digit rules, and reuses Part 1 input', () => {
    const sc = MOCK_SCENARIOS.find((s) => s.id === '2023-day6')!;
    const snap = extractor.extract(parseDoc(sc.html), sc.url);

    expect(snap.year).toBe(2023);
    expect(snap.maxDays).toBe(25);
    expect(snap.stars).toBe(1);
    expect(snap.solvedAnswers.part1).toBe('2269432');
    expect(snap.solvedAnswers.part2).toBeNull();
    expect(snap.activeSubmitLevel).toBe(2);

    const brief = purifier.purify(snap);
    const p1KeptText = brief.parts[0]!.items
      .filter((i) => i.kind === 'block')
      .map((i) => i.block.text)
      .join('\n');
    expect(p1KeptText).toContain('zero millimeters per millisecond');

    const p1Case = brief.testCases.find((t) => t.part === 1);
    const p2Case = brief.testCases.find((t) => t.part === 2);
    expect(p1Case?.expectedAnswer).toBe('288');
    expect(p2Case?.expectedAnswer).toBe('71503');
    expect(p2Case?.source).toBe('part1-reuse+code-em');
    expect(p2Case?.input).toBe(p1Case?.input);
  });

  it('ignores hidden replay form on 2* Final Day (2025/day/12) and marks Part 2 as epilogue', () => {
    const sc = MOCK_SCENARIOS.find((s) => s.id === '2025-day12')!;
    const snap = extractor.extract(parseDoc(sc.html), sc.url);

    expect(snap.year).toBe(2025);
    expect(snap.day).toBe(12);
    expect(snap.maxDays).toBe(12);
    expect(snap.isFinalDay).toBe(true);
    expect(snap.stars).toBe(2);
    expect(snap.activeSubmitLevel).toBeNull();

    const brief = purifier.purify(snap);
    expect(brief.parts[1]!.isStoryEpilogue).toBe(true);
    expect(brief.testCases.every((tc) => tc.part === 1)).toBe(true);
    expect(brief.testCases[0]?.expectedAnswer).toBe('2');
  });

  it('resolves active year on root "/" calendar via header link and handles Blink empty <p> & legacy <ul><li>', () => {
    const calDoc = parseDoc(`
      <html><body>
        <header><h1 class="title-event"><span class="title-event-wrap">λy.</span><a href="/2026">2026</a></h1></header>
        <main><pre class="calendar"><a class="calendar-day1 calendar-verycomplete">1</a></pre></main>
      </body></html>
    `);
    const calSnap = extractor.extract(calDoc, 'https://adventofcode.com/');
    expect(calSnap.year).toBe(2026);
    expect(calSnap.isCalendarPage).toBe(true);
    expect(calSnap.isPuzzlePage).toBe(false);

    // Blink empty <p></p> + legacy 2015 <ul><li> without <em>
    const legacyDoc = parseDoc(`
      <html><body><main><article class="day-desc">
        <h2>--- Day 1: Floor Counter ---</h2>
        <p>An opening character <code>(</code> means go up one floor, and <code>)</code> means go down one floor.</p>
        <p>For example:</p>
        <p></p>
        <ul>
          <li><code>(())</code> and <code>()()</code> both result in floor <code>0</code>.</li>
          <li><code>(((</code> results in floor <code>3</code>.</li>
        </ul>
        <p>To what floor do the instructions take you?</p>
      </article></main></body></html>
    `);
    const legacySnap = extractor.extract(legacyDoc, 'https://adventofcode.com/2015/day/1');
    const legacyBrief = purifier.purify(legacySnap);
    expect(legacyBrief.testCases).toHaveLength(3);
    expect(legacyBrief.testCases.map((c) => [c.input, c.expectedAnswer])).toEqual([
      ['(())', '0'],
      ['()()', '0'],
      ['(((', '3'],
    ]);
  });
});
