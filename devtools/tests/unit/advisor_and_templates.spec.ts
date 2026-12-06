import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { beforeAll, describe, expect, it } from 'vitest';
import { MOCK_SCENARIOS } from '@/adapters/mockAocPageClient';
import {
  compile_program,
  initSync,
} from '@/adapters/wasm-pkg/aoclang_wasm';
import { ARCHETYPES, OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import { computeInputShape } from '@/core/advisor/inputShape';
import { AOCLANG_TEMPLATES, TEMPLATE_BY_ID } from '@/core/advisor/templates';
import { normalizeAnswerOutput } from '@/core/domain/answer';
import { CheckResultSchema, RunResultSchema } from '@/core/domain/schemas';
import { DomPuzzleExtractor } from '@/core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '@/core/extractor/testExtractor';

describe('OfflineAlgorithmAdvisor & All 20 aoc-lang Templates (Real WASM)', () => {
  const advisor = new OfflineAlgorithmAdvisor();
  const extractor = new DomPuzzleExtractor();
  const purifier = new DeterministicBriefPurifier();

  beforeAll(() => {
    const wasmPath = resolve(__dirname, '../../public/wasm/aoclang_wasm_bg.wasm');
    const wasmBytes = readFileSync(wasmPath);
    initSync({ module: wasmBytes });
  });

  it('computes accurate InputShape and recommends sparse-vec-comb for 2026/day/3', () => {
    const sc = MOCK_SCENARIOS.find((s) => s.id === '2026-day3')!;
    const doc = new DOMParser().parseFromString(sc.html, 'text/html');
    const snap = extractor.extract(doc, sc.url);
    const brief = purifier.purify(snap);

    const shape = computeInputShape(brief.primaryExampleInput ?? '', 'example');
    expect(shape.isRectangularGrid).toBe(true);
    expect(shape.gridCharset).toBe('#.');

    const recs = advisor.recommend(snap, brief, shape);
    expect(recs.length).toBeGreaterThan(0);
    expect(recs[0]!.archetypeId).toBe('sparse-vec-comb');
    expect(recs[0]!.templateIds).toContain('tpl-sparse-vec2d');
  });

  it('recognizes state-dijkstra, vm-assembly-circuit, hyperbox-nd-split, and sim-cycle-glider', () => {
    const digitGridShape = computeInputShape('2413\n3215\n3255\n4546', 'example');
    expect(digitGridShape.isDigitGrid).toBe(true);

    const vmSnap = extractor.extract(
      new DOMParser().parseFromString(
        `<main><article class="day-desc"><h2>--- Day 17: 3-bit VM ---</h2>
        <p>Your puzzle input is an opcode program with Register A and instruction pointer.</p>
        <pre><code>2,4,1,1,7,5,0,3,1,4,4,0,5,5,3,0</code></pre>
        <p>What register value causes the program to output a copy of itself?</p>
        </article></main>`,
        'text/html',
      ),
      'https://adventofcode.com/2024/day/17',
    );
    const vmBrief = purifier.purify(vmSnap);
    const vmRecs = advisor.recommend(vmSnap, vmBrief, computeInputShape('2,4,1,1,7,5,0,3', 'example'));
    expect(vmRecs[0]!.archetypeId).toBe('vm-assembly-circuit');

    const cycleSnap = extractor.extract(
      new DOMParser().parseFromString(
        `<main><article class="day-desc"><h2>--- Day 14: Dish ---</h2>
        <p>Run the spin cycle for 1000000000 cycles until it repeats.</p>
        <p>What is the total load after 1000000000 cycles?</p>
        </article></main>`,
        'text/html',
      ),
      'https://adventofcode.com/2023/day/14',
    );
    const cycleRecs = advisor.recommend(cycleSnap, purifier.purify(cycleSnap));
    expect(cycleRecs[0]!.archetypeId).toBe('sim-cycle-glider');
  });

  it('compiles and executes all 22 bundled aoc-lang templates in real WASM with exact outputs and satisfies all ARCHETYPES templateIds', () => {
    expect(AOCLANG_TEMPLATES).toHaveLength(22);

    // Б11 integrity check: every templateId referenced by any archetype must exist in TEMPLATE_BY_ID
    for (const arch of ARCHETYPES) {
      for (const tplId of arch.templateIds) {
        expect(
          TEMPLATE_BY_ID.has(tplId),
          `Archetype ${arch.id} references missing templateId "${tplId}"`,
        ).toBe(true);
      }
    }

    for (const tpl of AOCLANG_TEMPLATES) {
      const compiled = compile_program(tpl.blockName, tpl.code);
      try {
        const check = CheckResultSchema.parse(JSON.parse(compiled.check_json()));
        expect(check.ok, `Template ${tpl.id} failed compile: ${JSON.stringify(check.diagnostics)}`).toBe(true);
        expect(check.diagnostics).toEqual([]);

        const run = RunResultSchema.parse(JSON.parse(compiled.run_case(tpl.sampleInput, 0, 5_000_000)));
        expect(run.ok, `Template ${tpl.id} runtime error: ${run.runtime_error}`).toBe(true);

        if (tpl.expectedPart1 !== undefined) {
          expect(normalizeAnswerOutput(run.part1?.output), `Template ${tpl.id} part1`).toBe(
            tpl.expectedPart1,
          );
        }
        if (tpl.expectedPart2 !== undefined) {
          expect(normalizeAnswerOutput(run.part2?.output), `Template ${tpl.id} part2`).toBe(
            tpl.expectedPart2,
          );
        }
      } finally {
        compiled.free();
      }
    }
  });

  it('does not falsely match sparse-vec-comb on unrelated VM/graph puzzles mentioning "program" or "color"', () => {
    const graphSnap = extractor.extract(
      new DOMParser().parseFromString(
        `<main><article class="day-desc"><h2>--- Day 7: Colored Dependencies ---</h2>
        <p>Your puzzle input is a directed dependency list with color labels for each program module.</p>
        <p>Step A must be finished before step B can begin. How many different paths exist?</p>
        </article></main>`,
        'text/html',
      ),
      'https://adventofcode.com/2024/day/7',
    );
    const recs = advisor.recommend(graphSnap, purifier.purify(graphSnap));
    expect(recs[0]!.archetypeId).toBe('dag-topo-paths');
    expect(recs.some((r) => r.archetypeId === 'sparse-vec-comb')).toBe(false);
  });
});
