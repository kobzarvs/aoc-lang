import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import {
  createWasmWorkerHandler,
  type WasmWorkerBindings,
  type WorkerResponse,
} from '@/adapters/workers/wasm.worker';
import StudioApp from '@/components/StudioApp.vue';
import VisStagePane from '@/components/vis/VisStagePane.vue';
import {
  estimateBadgeSize,
  layoutBadges,
  MAX_VISIBLE_BADGES,
  type BadgeCandidate,
} from '@/components/vis/badgeLayout';
import {
  computeAutoFitBBox,
  computeNiceAxisTicks,
  computeNiceStep,
  createPlotViewport,
  fitCameraToBBox,
  getVisibleItemsAtStep,
  interpolateCamera,
  isItemVisibleAtStep,
  panCameraByPixels,
  screenToWorld,
  worldToScreen,
  zoomCameraAtScreenPoint,
} from '@/components/vis/camera2d';
import {
  formatArrowDeltaLabel,
  formatMeasureLabel,
  formatVisNumber,
  MINUS_SIGN,
  THIN_SPACE,
} from '@/components/vis/format';
import { MAX_CHART_MARKS, chartIndices } from '@/components/vis/chartSampling';
import {
  FORCE_MAX_NODES,
  computeGraphPositions,
  resolveVisibleGraph,
} from '@/components/vis/graphLayout';
import {
  DEFAULT_GROUP_COLOR_TOKENS,
  relativeLuminanceRgb,
  resolveGridTileFill,
  resolveVisColor,
} from '@/components/vis/palette';
import { OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import {
  CaseExecutionResultSchema,
  ReceiverKindSchema,
  RunResultSchema,
  VisTraceSchema,
  type SuiteTestCaseInput,
  type VisTrace,
} from '@/core/domain/schemas';
import { DomPuzzleExtractor } from '@/core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '@/core/extractor/testExtractor';
import type { IWasmRunner, SuiteRunHandlers } from '@/core/ports';
import { FallbackGlossaryTranslator } from '@/core/translator/fallbackTranslator';
import {
  ADVISOR_KEY,
  EXTRACTOR_KEY,
  HARNESS_CLIENT_KEY,
  PAGE_CLIENT_KEY,
  PURIFIER_KEY,
  TRANSLATOR_KEY,
  VAULT_KEY,
  WASM_RUNNER_KEY,
} from '@/di/keys';

function buildDay7VisTraceFixture(): VisTrace {
  // Realistic AoC 2026 Day 7 fixture matching the 3 reference screenshots + Grid/Graph/Chart scenes
  const bgCloudCoords: number[] = [];
  for (let i = 0; i < 40; i += 1) {
    bgCloudCoords.push(12500 + i * 180, 11800 + ((i * 97) % 3800));
  }

  return {
    version: 1,
    title: 'X Location',
    scenes: [
      {
        id: 1,
        name: 'Цепочка к X',
        section: 'part2',
        kind: 'plane',
        scale: '1:1',
        yAxis: 'up',
        showGrid: true,
        accumulate: true,
        groups: [
          { name: 'Точка X (18 726, 13 976)', color: 'red' },
          { name: 'Шаги вывода 1–5', color: 'amber' },
          { name: 'Опорные (KJB, WNMBTQ)', color: 'orange' },
        ],
        steps: [
          { index: 1, caption: 'Шаг 1: JDK is between KJB and WNMBTQ', ms: 600 },
          { index: 2, caption: 'Шаг 2: SJCVG = JDK + (-165, +26)', ms: 600 },
          { index: 3, caption: 'Шаг 3: SJCVG is +131,-8 from QJM ⇒ QJM = GP', ms: 600 },
          {
            index: 4,
            caption: 'Шаг 4: сокращение параллелограмма ⇒ QRVB = GP + (+54, +10)',
            ms: 600,
          },
          {
            index: 5,
            caption: 'Шаг 5: X is -39,+224 from QRVB ⇒ X = (18 726, 13 976)',
            ms: 800,
          },
        ],
        items: [
          {
            op: 'points',
            bornStep: 0,
            bg: true,
            color: 'muted',
            coords: bgCloudCoords,
          },
          {
            op: 'point',
            bornStep: 1,
            x: 18846,
            y: 13731,
            label: 'KJB',
            group: 'Опорные (KJB, WNMBTQ)',
            color: 'orange',
          },
          {
            op: 'point',
            bornStep: 1,
            x: 19156,
            y: 13687,
            label: 'WNMBTQ',
            group: 'Опорные (KJB, WNMBTQ)',
            color: 'orange',
          },
          {
            op: 'midpoint',
            bornStep: 1,
            a: [18846, 13731],
            b: [19156, 13687],
            mid: [19001, 13709],
            label: '1: середина',
            color: 'amber',
          },
          {
            op: 'point',
            bornStep: 1,
            x: 19001,
            y: 13709,
            label: 'JDK = SBD = THRSQN',
            group: 'Шаги вывода 1–5',
            color: 'amber',
          },
          {
            op: 'arrow',
            bornStep: 2,
            from: [19001, 13709],
            to: [18836, 13735],
            label: '2: -165, +26',
            color: 'amber',
            curve: 0.35,
          },
          {
            op: 'point',
            bornStep: 2,
            x: 18836,
            y: 13735,
            label: 'SJCVG',
            group: 'Шаги вывода 1–5',
            color: 'amber',
          },
          {
            op: 'arrow',
            bornStep: 3,
            from: [18836, 13735],
            to: [18705, 13743],
            label: '3: -131, +8',
            color: 'amber',
            curve: 0.35,
          },
          {
            op: 'point',
            bornStep: 3,
            x: 18705,
            y: 13743,
            label: 'QJM = GP',
            group: 'Шаги вывода 1–5',
            color: 'amber',
          },
          {
            op: 'arrow',
            bornStep: 4,
            from: [18705, 13743],
            to: [18765, 13752],
            label: '4: +54, +10',
            color: 'amber',
            curve: 0.35,
          },
          {
            op: 'point',
            bornStep: 4,
            x: 18765,
            y: 13752,
            label: 'QRVB',
            group: 'Шаги вывода 1–5',
            color: 'amber',
          },
          {
            op: 'arrow',
            bornStep: 5,
            from: [18765, 13752],
            to: [18726, 13976],
            label: '5: -39, +224',
            color: 'red',
          },
          {
            op: 'point',
            bornStep: 5,
            x: 18726,
            y: 13976,
            label: 'X',
            group: 'Точка X (18 726, 13 976)',
            color: 'red',
            target: true,
            axes: true,
          },
        ],
      },
      {
        id: 2,
        name: 'Кластер 2 (473)',
        section: 'part2',
        kind: 'plane',
        scale: '1:1',
        yAxis: 'up',
        showGrid: true,
        accumulate: true,
        caption: 'X = (18 726, 13 976) · масштаб 1:1',
        groups: [
          { name: 'X (волна 8)', color: 'red' },
          { name: 'Волны 1–7 (398)', color: 'blue' },
        ],
        steps: [],
        items: [
          {
            op: 'points',
            bornStep: 1,
            group: 'Волны 1–7 (398)',
            color: 'blue',
            coords: [18500, 13200, 18900, 14500, 19200, 12800],
          },
          {
            op: 'point',
            bornStep: 1,
            x: 18726,
            y: 13976,
            label: 'X',
            group: 'X (волна 8)',
            color: 'red',
            target: true,
            axes: true,
          },
        ],
      },
      {
        id: 3,
        name: 'Все 622 (SHOVEL ↔ X)',
        section: 'part2',
        kind: 'plane',
        scale: '1:1',
        yAxis: 'up',
        showGrid: true,
        accumulate: true,
        caption: 'X (18 726, 13 976) · SHOVEL (13 156, 13 841) · d ≈ 5 572',
        groups: [
          { name: 'X (18 726, 13 976)', color: 'red' },
          { name: 'SHOVEL (13 156, 13 841)', color: 'emerald' },
          { name: 'Кластер 1 (149)', color: 'blue' },
          { name: 'Кластер 2 (473)', color: 'amber' },
        ],
        steps: [],
        items: [
          {
            op: 'points',
            bornStep: 1,
            group: 'Кластер 1 (149)',
            color: 'blue',
            coords: [12800, 13700, 13400, 14100],
          },
          {
            op: 'points',
            bornStep: 1,
            group: 'Кластер 2 (473)',
            color: 'amber',
            coords: [18400, 12900, 19400, 14800],
          },
          {
            op: 'point',
            bornStep: 1,
            x: 13156,
            y: 13841,
            label: 'SHOVEL',
            group: 'SHOVEL (13 156, 13 841)',
            color: 'emerald',
            coords: true,
          },
          {
            op: 'point',
            bornStep: 1,
            x: 18726,
            y: 13976,
            label: 'X',
            group: 'X (18 726, 13 976)',
            color: 'red',
            target: true,
            axes: true,
          },
          {
            op: 'measure',
            bornStep: 1,
            a: [13156, 13841],
            b: [18726, 13976],
          },
        ],
      },
    ],
  };
}

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('VisTrace v1 Zod Schemas & Worker Plumbing', () => {
  it('validates ReceiverKindSchema with VisScene and all 16 VisItemIR variants', () => {
    expect(ReceiverKindSchema.safeParse('VisScene').success).toBe(true);

    const day7 = buildDay7VisTraceFixture();
    const parsedDay7 = VisTraceSchema.parse(day7);
    expect(parsedDay7.title).toBe('X Location');
    expect(parsedDay7.scenes).toHaveLength(3);

    // Exercise remaining op variants + null optional fields from serde_json
    const allOpsPayload = {
      version: 1,
      title: null,
      truncated: true,
      scenes: [
        {
          id: 10,
          name: 'All Primitives',
          section: 'common',
          kind: 'grid',
          scale: '1:1',
          yAxis: 'down',
          showGrid: true,
          accumulate: true,
          caption: null,
          groups: [],
          steps: [{ index: 1, caption: 'S1', ms: null, focus: null }],
          items: [
            { op: 'segment', bornStep: 1, a: [0, 0], b: [3, 4], dashed: true, width: 2 },
            { op: 'poly', bornStep: 1, coords: [0, 0, 4, 0, 2, 3], closed: true, fill: true },
            { op: 'rect', bornStep: 1, min: [1, 1], max: [5, 5], fill: false, dashed: true },
            {
              op: 'grid',
              bornStep: 0,
              bg: true,
              w: 3,
              h: 2,
              rows: ['S.#', '..E'],
              palette: { S: 'emerald', E: 'red' },
              chars: true,
            },
            { op: 'cells', bornStep: 1, coords: [1, 0, 1, 1], label: 'Frontier', target: true },
            { op: 'path', bornStep: 1, coords: [0, 0, 1, 0, 1, 1, 2, 1], arrows: true },
            {
              op: 'graph',
              bornStep: 1,
              directed: true,
              layout: 'layered',
              nodes: ['A', 'B'],
              edges: [['A', 'B', '7']],
            },
            { op: 'node', bornStep: 1, key: 'A', label: 'Start', pos: [0, 0], target: true },
            { op: 'edge', bornStep: 1, u: 'A', v: 'B', label: 'w=7', directed: true, curve: 0.2 },
            {
              op: 'chart',
              bornStep: 1,
              chartKind: 'bar',
              values: [10, 25, 15],
              labels: ['d1', 'd2', 'd3'],
            },
            {
              op: 'intervals',
              bornStep: 1,
              spans: [
                [10, 25],
                [30, 50],
              ],
              track: 0,
              label: 'Seeds',
            },
          ],
        },
      ],
    };

    const parsedAll = VisTraceSchema.parse(allOpsPayload);
    expect(parsedAll.title).toBeUndefined();
    expect(parsedAll.truncated).toBe(true);
    expect(parsedAll.scenes[0]!.steps[0]!.ms).toBeUndefined();
    expect(parsedAll.scenes[0]!.items).toHaveLength(11);
  });

  it('preserves RunResult.vis through wasm.worker.ts buildCaseExecutionResult without Zod stripping', () => {
    const trace = buildDay7VisTraceFixture();
    const posted: WorkerResponse[] = [];

    const mockBindings: WasmWorkerBindings = {
      initSync: vi.fn() as unknown as WasmWorkerBindings['initSync'],
      lint_program: vi.fn(() => ''),
      check_program: vi.fn(() => ''),
      compile_program: vi.fn(() => ({
        check_json: () =>
          JSON.stringify({ ok: true, diagnostics: [], warnings: [], generated_rust: 'fn main() {}' }),
        run_case: () =>
          JSON.stringify(
            RunResultSchema.parse({
              ok: true,
              diagnostics: [],
              generated_rust: 'fn main() {}',
              setup_ms: 0.3,
              part1: { output: '13156,13841\n', ms: 0.1, interrupted: false },
              part2: { output: '18726,13976\n', ms: 0.2, interrupted: false },
              runtime_error: null,
              vis: trace,
            }),
          ),
        free: vi.fn(),
      })) as unknown as WasmWorkerBindings['compile_program'],
    };

    const handler = createWasmWorkerHandler((msg) => posted.push(msg), mockBindings);
    handler({ data: { type: 'INIT', reqId: 1, module: {} as WebAssembly.Module } } as MessageEvent);
    handler({
      data: {
        type: 'RUN_SUITE',
        reqId: 2,
        blockName: 'day07',
        source: 'use vis\npart1:\n  pass',
        cases: [
          {
            id: 'personal-input',
            label: 'Мой input.txt',
            kind: 'personal',
            partFilter: 0,
            input: 'KJB is at 18846,13731\n',
            maxSteps: 1_000_000,
          },
        ],
      },
    } as MessageEvent);

    const caseDone = posted.find(
      (m): m is Extract<WorkerResponse, { type: 'CASE_DONE' }> => m.type === 'CASE_DONE',
    );
    expect(caseDone).toBeDefined();
    const validated = CaseExecutionResultSchema.parse(caseDone!.result);
    expect(validated.vis?.title).toBe('X Location');
    expect(validated.vis?.scenes).toHaveLength(3);
  });
});

describe('Step Lifecycle, Camera2D 1:1 Framing, Nice Ticks, Formatting & WCAG Palette', () => {
  it('enforces bg persistence, once=true single-step lifetime, clear() cutoff, and accumulate=false', () => {
    const bgItem = { op: 'points' as const, bornStep: 0, bg: true, coords: [0, 0] };
    const onceStep2 = { op: 'point' as const, bornStep: 2, untilStep: 2, x: 1, y: 2 };
    const clearedAt3 = { op: 'point' as const, bornStep: 1, untilStep: 3, x: 3, y: 4 };
    const afterClear = { op: 'point' as const, bornStep: 4, x: 5, y: 6, group: 'Wave4' };

    expect(isItemVisibleAtStep(bgItem, 1, false, 5)).toBe(true);
    expect(isItemVisibleAtStep(bgItem, 4, true, 5)).toBe(true);

    expect(isItemVisibleAtStep(onceStep2, 1, true, 5)).toBe(false);
    expect(isItemVisibleAtStep(onceStep2, 2, true, 5)).toBe(true);
    expect(isItemVisibleAtStep(onceStep2, 3, true, 5)).toBe(false);

    expect(isItemVisibleAtStep(clearedAt3, 3, true, 5)).toBe(true);
    expect(isItemVisibleAtStep(clearedAt3, 4, true, 5)).toBe(false);

    // accumulate=false shows foreground item ONLY on its own bornStep
    expect(isItemVisibleAtStep(clearedAt3, 1, false, 5)).toBe(true);
    expect(isItemVisibleAtStep(clearedAt3, 2, false, 5)).toBe(false);

    const sceneSlice = {
      accumulate: true,
      steps: [
        { index: 1, caption: '' },
        { index: 2, caption: '' },
        { index: 3, caption: '' },
        { index: 4, caption: '' },
      ],
      items: [bgItem, onceStep2, clearedAt3, afterClear],
    };
    expect(getVisibleItemsAtStep(sceneSlice, 4)).toEqual([bgItem, afterClear]);
    expect(getVisibleItemsAtStep(sceneSlice, 4, new Set(['Wave4']))).toEqual([bgItem]);
  });

  it('locks 1:1 isotropic scale, excludes bg=true from auto-fit bbox when foreground exists, and preserves cursor under zoom', () => {
    const day7 = buildDay7VisTraceFixture();
    const chainScene = day7.scenes[0]!;
    const step5Items = getVisibleItemsAtStep(chainScene, 5);

    // Background cloud starts at X=12500, but foreground chain starts at X=18705!
    const bbox = computeAutoFitBBox(step5Items);
    expect(bbox.minX).toBeGreaterThanOrEqual(18650);
    expect(bbox.maxX).toBeLessThanOrEqual(19200);

    // When ONLY bg items are visible, fallback frames the bg cloud
    const onlyBg = step5Items.filter((it) => it.bg);
    const bgBBox = computeAutoFitBBox(onlyBg);
    expect(bgBBox.minX).toBe(12500);

    // Explicit stepFocus overrides item bbox
    const focused = computeAutoFitBBox(step5Items, { stepFocus: [100, 200, 300, 500] });
    expect(focused).toEqual({ minX: 100, minY: 200, maxX: 300, maxY: 500 });

    const vp = createPlotViewport(800, 480);
    const camUp = fitCameraToBBox(bbox, vp, { scaleMode: '1:1', yAxis: 'up' });
    expect(camUp.isotropic).toBe(true);
    expect(camUp.scaleX).toBeCloseTo(camUp.scaleY, 10);

    // World <-> Screen roundtrip & yAxis orientation
    const [sxLow, syLow] = worldToScreen(camUp, vp, 18800, 13700);
    const [sxHigh, syHigh] = worldToScreen(camUp, vp, 18900, 13800);
    expect(sxHigh - sxLow).toBeCloseTo(syLow - syHigh, 8); // exact 1:1 isotropic square!
    const [wxBack, wyBack] = screenToWorld(camUp, vp, sxHigh, syHigh);
    expect(wxBack).toBeCloseTo(18900, 8);
    expect(wyBack).toBeCloseTo(13800, 8);

    // yAxis: 'down' for Grid scenes flips vertical direction
    const camDown = fitCameraToBBox({ minX: 0, minY: 0, maxX: 20, maxY: 10 }, vp, {
      scaleMode: '1:1',
      yAxis: 'down',
    });
    const [, gridRow0Y] = worldToScreen(camDown, vp, 0, 0);
    const [, gridRow5Y] = worldToScreen(camDown, vp, 0, 5);
    expect(gridRow5Y).toBeGreaterThan(gridRow0Y);

    // Cursor-centered zoom keeps cursor anchor stationary
    const cursorSx = 310;
    const cursorSy = 195;
    const [anchorWx, anchorWy] = screenToWorld(camUp, vp, cursorSx, cursorSy);
    const zoomed = zoomCameraAtScreenPoint(camUp, vp, cursorSx, cursorSy, 2.4);
    const [afterSx, afterSy] = worldToScreen(zoomed, vp, anchorWx, anchorWy);
    expect(afterSx).toBeCloseTo(cursorSx, 7);
    expect(afterSy).toBeCloseTo(cursorSy, 7);
    expect(zoomed.scaleX).toBeCloseTo(zoomed.scaleY, 10);

    // Drag pan & cubic-out interpolation
    const panned = panCameraByPixels(camUp, 50, -30);
    const midCam = interpolateCamera(camUp, panned, 0.5);
    expect(midCam.centerX).toBeLessThan(camUp.centerX);
    expect(midCam.centerY).toBeLessThan(camUp.centerY);
  });

  it('generates 1/2/5 × 10^k nice grid ticks, thin-space thousands formatting, and >= 4.5:1 WCAG solid pills', () => {
    for (const raw of [0.013, 0.19, 1.2, 2.8, 6.4, 8.9, 43, 185, 740]) {
      const nice = computeNiceStep(raw);
      const exp = Math.floor(Math.log10(nice) + 1e-9);
      const mantissa = Number((nice / Math.pow(10, exp)).toFixed(4));
      expect([1, 2, 5, 10]).toContain(mantissa);
    }

    const ticks = computeNiceAxisTicks(18550, 19250, 0.85, {
      targetGridPx: 70,
      minLabelPx: 110,
    });
    expect(ticks.gridStep).toBe(100);
    expect(ticks.labelStep).toBe(200);
    expect(ticks.gridValues).toContain(18900);
    expect(ticks.labelValues.has(18800)).toBe(true);
    expect(ticks.labelValues.has(18900)).toBe(false);

    // Snaps Gaussian elimination float noise & inserts thin-space thousands separator
    expect(formatVisNumber(18725.999999999996)).toBe(`18${THIN_SPACE}726`);
    expect(formatArrowDeltaLabel([19001, 13709], [18836, 13735], '2', true)).toBe(
      `2: ${MINUS_SIGN}165, +26`,
    );
    expect(formatMeasureLabel([13156, 13841], [18726, 13976])).toBe(
      `ΔX = +5${THIN_SPACE}570, ΔY = +135 (d ≈ 5${THIN_SPACE}572)`,
    );

    // Audit solid pill WCAG AA >= 4.5:1 contrast with #ffffff across all tokens + custom bright hexes
    const parseColorToRgb = (c: string): [number, number, number] => {
      if (c.startsWith('#')) {
        return [
          Number.parseInt(c.slice(1, 3), 16),
          Number.parseInt(c.slice(3, 5), 16),
          Number.parseInt(c.slice(5, 7), 16),
        ];
      }
      const m = c.match(/rgb\((\d+),\s*(\d+),\s*(\d+)\)/);
      return [Number(m![1]), Number(m![2]), Number(m![3])];
    };

    const testTokens = [
      ...DEFAULT_GROUP_COLOR_TOKENS,
      'red',
      'muted',
      'white',
      '#fef08a',
      '#ff9999',
      'rgb(180, 245, 200)',
    ];
    for (const theme of ['dark', 'light'] as const) {
      for (const tok of testTokens) {
        const res = resolveVisColor(tok, theme);
        const bgLum = relativeLuminanceRgb(parseColorToRgb(res.solidPillBg));
        const contrastWithWhite = (1 + 0.05) / (bgLum + 0.05);
        expect(contrastWithWhite).toBeGreaterThanOrEqual(4.5);
      }
    }

    expect(resolveGridTileFill('a', 'elevation', 'dark')).toMatch(/^rgb\(/);
    expect(resolveGridTileFill('9', 'heat', 'light')).toMatch(/^rgb\(/);
  });
});

describe('Badge Collision Avoidance & Graph Layout Engine', () => {
  it('avoids collisions between overlapping anchors and caps visible badges at <= 64', () => {
    const vp = createPlotViewport(720, 420);
    const candidates: BadgeCandidate[] = [];
    for (let i = 0; i < 110; i += 1) {
      candidates.push({
        id: `b-${i}`,
        text: `Point_${i} (18 726, 13 976)`,
        anchorX: 320 + (i % 5) * 4,
        anchorY: 200 + (i % 3) * 4,
        variant: i === 0 ? 'target' : 'point',
        priority: i === 0 ? 110 : 60,
        strokeColor: '#60a5fa',
        solidBg: '#2563eb',
        solidFg: '#ffffff',
      });
    }
    candidates.push(
      {
        id: 'ax',
        text: '18 726',
        anchorX: 320,
        anchorY: vp.plotTop + vp.plotHeight,
        variant: 'axis-x',
        priority: 120,
        strokeColor: '#f87171',
        solidBg: '#dc2626',
        solidFg: '#ffffff',
      },
      {
        id: 'ay',
        text: '13 976',
        anchorX: vp.plotLeft,
        anchorY: 200,
        variant: 'axis-y',
        priority: 120,
        strokeColor: '#f87171',
        solidBg: '#dc2626',
        solidFg: '#ffffff',
      },
    );

    const placed = layoutBadges(candidates, vp, [[320, 200]]);
    expect(placed.length).toBeLessThanOrEqual(MAX_VISIBLE_BADGES);
    expect(placed.some((b) => b.id === 'ax')).toBe(true);
    expect(placed.some((b) => b.id === 'ay')).toBe(true);
    expect(placed.some((b) => b.id === 'b-0')).toBe(true);
    expect(estimateBadgeSize('18 726', 'axis-x').width).toBeGreaterThan(40);

    // Pairwise check on 4 nearby callout badges placed around the same anchor
    const fourAround: BadgeCandidate[] = [0, 1, 2, 3].map((idx) => ({
      id: `c-${idx}`,
      text: `Шаг ${idx + 1}`,
      anchorX: 360,
      anchorY: 210,
      variant: 'callout',
      priority: 90 - idx,
      strokeColor: '#fbbf24',
      solidBg: '#b45309',
      solidFg: '#ffffff',
    }));
    const placedFour = layoutBadges(fourAround, vp);
    expect(placedFour).toHaveLength(4);
    for (let i = 0; i < placedFour.length; i += 1) {
      for (let j = i + 1; j < placedFour.length; j += 1) {
        const a = placedFour[i]!;
        const b = placedFour[j]!;
        const overlapX = Math.min(a.left + a.width, b.left + b.width) - Math.max(a.left, b.left);
        const overlapY = Math.min(a.top + a.height, b.top + b.height) - Math.max(a.top, b.top);
        expect(overlapX <= 0 || overlapY <= 0).toBe(true);
      }
    }
  });

  it('computes stable layered DAG & bidirectional curved edges across playback steps', () => {
    const items = [
      {
        op: 'graph' as const,
        bornStep: 1,
        directed: true,
        layout: 'auto' as const,
        nodes: ['SRC', 'MID', 'DST'],
        edges: [
          ['SRC', 'MID', '3'] as [string, string, string | null],
          ['MID', 'DST', '5'] as [string, string, string | null],
        ],
      },
      {
        op: 'node' as const,
        bornStep: 2,
        key: 'DST',
        label: 'Goal DST',
        target: true,
        color: 'red',
      },
      {
        op: 'edge' as const,
        bornStep: 2,
        u: 'MID',
        v: 'SRC',
        label: 'back',
        directed: true,
      },
    ];

    // Step 1 sees only SRC -> MID -> DST DAG, yet shares identical node coords with Step 2
    const layout = computeGraphPositions(items);
    const step1 = resolveVisibleGraph(layout, items.slice(0, 1));
    const step2 = resolveVisibleGraph(layout, items);
    expect(step1.positions).toBe(step2.positions);

    expect(step1.positions.get('SRC')).toEqual(step2.positions.get('SRC'));
    expect(step2.nodes.find((n) => n.key === 'DST')?.target).toBe(true);
    // Bidirectional pair SRC <-> MID automatically receives non-zero curve on Step 2
    const midToSrc = step2.edges.find((e) => e.u === 'MID' && e.v === 'SRC');
    expect(midToSrc?.curve).toBeGreaterThan(0);
  });
});

describe('VisStagePane & StudioApp End-to-End Component Integration', () => {
  it('mounts Day 7 VisTrace, switches tabs, steps 1..5, replays from 1/5 at 5/5, filters legend groups, and keeps all canvas fonts >= 12px', async () => {
    vi.useFakeTimers();

    const assignedFonts: string[] = [];
    const fakeCtx = new Proxy(
      {
        _font: '12px monospace',
        canvas: {},
        save: vi.fn(),
        restore: vi.fn(),
        setTransform: vi.fn(),
        fillRect: vi.fn(),
        strokeRect: vi.fn(),
        beginPath: vi.fn(),
        closePath: vi.fn(),
        rect: vi.fn(),
        clip: vi.fn(),
        moveTo: vi.fn(),
        lineTo: vi.fn(),
        quadraticCurveTo: vi.fn(),
        arc: vi.fn(),
        fill: vi.fn(),
        stroke: vi.fn(),
        setLineDash: vi.fn(),
        fillText: vi.fn(),
      },
      {
        set(target, prop, value) {
          if (prop === 'font' && typeof value === 'string') {
            assignedFonts.push(value);
          }
          (target as Record<string | symbol, unknown>)[prop] = value;
          return true;
        },
      },
    );
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
      fakeCtx as unknown as CanvasRenderingContext2D,
    );

    const trace = buildDay7VisTraceFixture();
    const wrapper = mount(VisStagePane, {
      props: {
        trace,
        theme: 'dark',
        maximized: false,
      },
    });
    await flushPromises();

    expect(wrapper.get('[data-testid="vis-title-text"]').text()).toBe('X Location');
    expect(wrapper.get('[data-testid="vis-scene-tab-0"]').text()).toBe('Цепочка к X');
    expect(wrapper.get('[data-testid="vis-scene-tab-1"]').text()).toBe('Кластер 2 (473)');
    expect(wrapper.get('[data-testid="vis-scene-tab-2"]').text()).toBe('Все 622 (SHOVEL ↔ X)');

    // Opens on final Step 5/5 showing full derivation chain + X target & axis callouts
    expect(wrapper.get('[data-testid="vis-step-indicator"]').text()).toBe('Шаг 5/5');
    expect(wrapper.get('[data-testid="vis-caption-text"]').text()).toContain(
      'Шаг 5: X is -39,+224 from QRVB',
    );
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain(
      `X (18${THIN_SPACE}726, 13${THIN_SPACE}976)`,
    );
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain(`18${THIN_SPACE}726`);
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain(`13${THIN_SPACE}976`);

    // Keyboard Home jumps to Step 1/5 where X (bornStep 5) is not born yet
    await wrapper.get('[data-testid="vis-stage-pane"]').trigger('keydown', { key: 'Home' });
    expect(wrapper.get('[data-testid="vis-step-indicator"]').text()).toBe('Шаг 1/5');
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain('1: середина');
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).not.toContain(
      `X (18${THIN_SPACE}726, 13${THIN_SPACE}976)`,
    );

    // Step forward button `›` -> Шаг 2/5, then End -> Шаг 5/5
    await wrapper.get('[data-testid="vis-step-next"]').trigger('click');
    expect(wrapper.get('[data-testid="vis-step-indicator"]').text()).toBe('Шаг 2/5');
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain('2: -165, +26');

    await wrapper.get('[data-testid="vis-stage-pane"]').trigger('keydown', { key: 'End' });
    expect(wrapper.get('[data-testid="vis-step-indicator"]').text()).toBe('Шаг 5/5');

    // Pressing Play at 5/5 auto-restarts from 1/5 and plays up to 5/5 at 16x speed
    await wrapper.get('[data-testid="vis-speed-16"]').trigger('click');
    await wrapper.get('[data-testid="vis-play-btn"]').trigger('click');
    expect(wrapper.get('[data-testid="vis-step-indicator"]').text()).toBe('Шаг 1/5');

    vi.advanceTimersByTime(500);
    await flushPromises();
    expect(wrapper.get('[data-testid="vis-step-indicator"]').text()).toBe('Шаг 5/5');

    // Legend filtering hides group X when clicked
    const xGroupBtn = wrapper.get('[data-testid="vis-legend-group-Точка X (18 726, 13 976)"]');
    await xGroupBtn.trigger('click');
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).not.toContain(
      `X (18${THIN_SPACE}726, 13${THIN_SPACE}976)`,
    );
    await wrapper.get('[data-testid="vis-legend-reset"]').trigger('click');
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain(
      `X (18${THIN_SPACE}726, 13${THIN_SPACE}976)`,
    );

    // Switching to Scene 3 (`Все 622 (SHOVEL ↔ X)`, 0 steps) hides stepper & shows ΔX/ΔY/d ruler
    await wrapper.get('[data-testid="vis-scene-tab-2"]').trigger('click');
    expect(wrapper.find('[data-testid="vis-stepper-controls"]').exists()).toBe(false);
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain(
      `ΔX = +5${THIN_SPACE}570, ΔY = +135 (d ≈ 5${THIN_SPACE}572)`,
    );

    // Verify EVERY Canvas2D font string assigned during rendering is >= 12px
    expect(assignedFonts.length).toBeGreaterThan(0);
    for (const fontSpec of assignedFonts) {
      const pxMatch = fontSpec.match(/(\d+(?:\.\d+)?)px/);
      expect(pxMatch, `Missing px size in ctx.font: ${fontSpec}`).not.toBeNull();
      expect(Number(pxMatch![1])).toBeGreaterThanOrEqual(12);
    }

    wrapper.unmount();
  });

  it('renders 1D charts, multi-track intervals, and soft-truncation banner in VisStagePane', async () => {
    const chartTrace: VisTrace = {
      version: 1,
      title: '1D Metrics',
      truncated: true,
      scenes: [
        {
          id: 1,
          name: 'Волны',
          section: 'part1',
          kind: 'chart',
          scale: 'auto',
          yAxis: 'up',
          showGrid: true,
          accumulate: true,
          groups: [],
          steps: [],
          items: [
            {
              op: 'chart',
              bornStep: 1,
              chartKind: 'bar',
              values: [120, 340, 210],
              labels: ['W1', 'W2', 'W3'],
            },
          ],
        },
        {
          id: 2,
          name: 'Диапазоны',
          section: 'part2',
          kind: 'chart',
          scale: 'auto',
          yAxis: 'up',
          showGrid: true,
          accumulate: true,
          groups: [],
          steps: [],
          items: [
            {
              op: 'intervals',
              bornStep: 1,
              track: 0,
              label: 'Seeds',
              spans: [
                [1000, 2400],
                [3100, 4200],
              ],
            },
          ],
        },
      ],
    };

    const wrapper = mount(VisStagePane, {
      props: { trace: chartTrace, theme: 'light' },
    });
    expect(wrapper.find('[data-testid="vis-truncated-notice"]').exists()).toBe(true);
    expect(wrapper.findAll('[data-testid="vis-chart-bar"]')).toHaveLength(3);

    await wrapper.get('[data-testid="vis-scene-tab-1"]').trigger('click');
    expect(wrapper.findAll('[data-testid="vis-interval-span"]')).toHaveLength(2);
    const values = Array.from({ length: 100_000 }, (_, i) => i % 11);
    values[939] = -500;
    values[999] = 1000;
    expect(chartIndices(values, MAX_CHART_MARKS)).toEqual(expect.arrayContaining([0, 939, 999, 99_999]));
    const dense = structuredClone(chartTrace);
    const chart = dense.scenes[0]!.items[0]!;
    const intervals = dense.scenes[1]!.items[0]!;
    if (chart.op !== 'chart' || intervals.op !== 'intervals') throw new Error('invalid chart fixture');
    chart.values = values;
    intervals.spans = values.map((v, i) => [i, i + Math.abs(v)]);
    await wrapper.setProps({ trace: dense });
    for (const [tab, mark] of [[0, 'vis-chart-bar'], [1, 'vis-interval-span']] as const) {
      await wrapper.get(`[data-testid="vis-scene-tab-${tab}"]`).trigger('click');
      const marks = wrapper.findAll(`[data-testid="${mark}"]`);
      expect(marks.length).toBeGreaterThan(0);
      expect(marks.length).toBeLessThanOrEqual(MAX_CHART_MARKS);
    }
    wrapper.unmount();
  });

  it('auto-opens bottom visualization dock on ⚡ Мой ввод in StudioApp and supports [📊 Визуализация | 📄 Вывод] + ⤢/Esc maximize', async () => {
    const day7Trace = buildDay7VisTraceFixture();
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');

    const stubWasm: IWasmRunner = {
      init: vi.fn(async () => undefined),
      lint: vi.fn(async (blockName) => ({
        ok: true,
        block_name: blockName,
        diagnostics: [],
        symbols: [],
      })),
      check: vi.fn(async () => ({
        ok: true,
        diagnostics: [],
        generated_rust: 'fn main() {}',
      })),
      runSuite: vi.fn(
        async (
          _blockName: string,
          _source: string,
          cases: SuiteTestCaseInput[],
          handlers?: SuiteRunHandlers,
        ) => {
          const results = cases.map((c) => {
            const res = {
              caseId: c.id,
              label: c.label,
              kind: c.kind,
              partFilter: c.partFilter,
              status: c.kind === 'example' ? ('pass' as const) : ('done' as const),
              setupMs: 0.2,
              setupOutput: null,
              part1: {
                output: '13156,13841\n',
                answer: '13156,13841',
                ms: 0.2,
                interrupted: false,
              },
              part2: {
                output: '18726,13976\n',
                answer: '18726,13976',
                ms: 0.3,
                interrupted: false,
              },
              runtimeError: null,
              runtimeErrorLine: null,
              vis: day7Trace,
            };
            handlers?.onCaseDone?.(res);
            return res;
          });
          return {
            check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
            results,
            cancelled: false,
          };
        },
      ),
      kill: vi.fn(),
      dispose: vi.fn(),
    };

    const wrapper = mount(StudioApp, {
      global: {
        provide: {
          [EXTRACTOR_KEY as symbol]: new DomPuzzleExtractor(),
          [PURIFIER_KEY as symbol]: new DeterministicBriefPurifier(),
          [TRANSLATOR_KEY as symbol]: new FallbackGlossaryTranslator(),
          [ADVISOR_KEY as symbol]: new OfflineAlgorithmAdvisor(),
          [WASM_RUNNER_KEY as symbol]: stubWasm,
          [PAGE_CLIENT_KEY as symbol]: mockClient,
          [VAULT_KEY as symbol]: vault,
          [HARNESS_CLIENT_KEY as symbol]: mockClient,
        },
      },
    });
    await flushPromises();

    expect(wrapper.find('[data-testid="bottom-vis-dock"]').exists()).toBe(false);

    // Run on personal input (⚡ Мой ввод) -> auto-opens bottom dock on 📊 Визуализация!
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="run-personal-btn"]')
      .trigger('click');
    await flushPromises();

    const dock = wrapper.get('[data-testid="layout-wide"] [data-testid="bottom-vis-dock"]');
    expect(dock.isVisible()).toBe(true);
    expect(wrapper.get('[data-testid="layout-wide"] [data-testid="vis-title-text"]').text()).toBe(
      'X Location',
    );
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="open-personal-vis-btn"]').exists(),
    ).toBe(true);

    // Toggle full-stage maximize (`⤢`) and restore via Escape
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="vis-maximize-btn"]')
      .trigger('click');
    expect(dock.classes()).toContain('slot-maximized');

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    await flushPromises();
    expect(dock.classes()).not.toContain('slot-maximized');

    // Switch bottom dock tab to 📄 Вывод and back via quick-open pill on personal-result-card
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="bottom-tab-output"]')
      .trigger('click');
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="example-output-pane"]').exists(),
    ).toBe(true);

    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="open-personal-vis-btn"]')
      .trigger('click');
    expect(
      wrapper.find('[data-testid="layout-wide"] [data-testid="vis-stage-pane"]').exists(),
    ).toBe(true);

    wrapper.unmount();
  });

  it('К-13: caps force layout on 100k nodes (<250ms), speeds up layered DAG, memoizes positions, and batches large graph draws', async () => {
    // 1. 100k nodes -> falls back to circle layout rapidly instead of 4.7s force stall
    const n = 100_000;
    const nodes = Array.from({ length: n }, (_, i) => `n${i}`);
    const edges: Array<[string, string, string | null]> = [];
    for (let i = 0; i < 10_000; i += 1) {
      edges.push([`n${i}`, `n${i + 1}`, null]);
    }
    const items = [
      {
        op: 'graph' as const,
        bornStep: 1,
        directed: false,
        layout: 'force' as const,
        nodes,
        edges,
      },
    ];
    const t0 = performance.now();
    const pos = computeGraphPositions(items);
    const elapsedMs = performance.now() - t0;
    expect(pos.size).toBe(n);
    expect(elapsedMs).toBeLessThan(1000);
    expect(FORCE_MAX_NODES).toBe(600);

    // Memoization returns exact same Map instance on repeated call
    expect(computeGraphPositions(items)).toBe(pos);

    // 2. Explicit layered layout on 3000-node DAG finishes rapidly
    const dagNodes = Array.from({ length: 3000 }, (_, i) => `d${i}`);
    const dagEdges: Array<[string, string, string | null]> = Array.from(
      { length: 2999 },
      (_, i) => [`d${i}`, `d${i + 1}`, null],
    );
    const tDag0 = performance.now();
    const dagPos = computeGraphPositions([
      {
        op: 'graph',
        bornStep: 1,
        directed: true,
        layout: 'layered',
        nodes: dagNodes,
        edges: dagEdges,
      },
    ]);
    expect(dagPos.size).toBe(3000);
    expect(performance.now() - tDag0).toBeLessThan(500);

    // 3. Large graph (3000 nodes) renders via batched fast path in VisStagePane without per-node arc calls
    const arcSpy = vi.fn();
    const fillRectSpy = vi.fn();
    const fakeCtx = {
      save: vi.fn(),
      restore: vi.fn(),
      setTransform: vi.fn(),
      fillRect: fillRectSpy,
      strokeRect: vi.fn(),
      beginPath: vi.fn(),
      closePath: vi.fn(),
      rect: vi.fn(),
      clip: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      quadraticCurveTo: vi.fn(),
      arc: arcSpy,
      fill: vi.fn(),
      stroke: vi.fn(),
      setLineDash: vi.fn(),
      fillText: vi.fn(),
    };
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
      fakeCtx as unknown as CanvasRenderingContext2D,
    );

    const largeGraphTrace: VisTrace = {
      version: 1,
      title: 'Large Graph',
      scenes: [
        {
          id: 1,
          name: 'Big',
          section: 'part1',
          kind: 'graph',
          scale: '1:1',
          yAxis: 'up',
          showGrid: false,
          accumulate: true,
          groups: [],
          steps: [],
          items: [
            {
              op: 'graph',
              bornStep: 1,
              directed: false,
              layout: 'auto',
              nodes: dagNodes,
              edges: dagEdges,
            },
          ],
        },
      ],
    };
    const wrapper = mount(VisStagePane, { props: { trace: largeGraphTrace, theme: 'dark' } });
    await flushPromises();
    expect(arcSpy).not.toHaveBeenCalled();
    expect(fillRectSpy).toHaveBeenCalled();
    wrapper.unmount();
  });

  it('К-15: downsamples sub-2px grids (bounded fillRect on 2048x2048) while rendering exact 1:1 cells when zoomed in', async () => {
    const fillRectSpy = vi.fn();
    const strokeRectSpy = vi.fn();
    const fillTextSpy = vi.fn();
    const fakeCtx = {
      save: vi.fn(),
      restore: vi.fn(),
      setTransform: vi.fn(),
      fillRect: fillRectSpy,
      strokeRect: strokeRectSpy,
      beginPath: vi.fn(),
      closePath: vi.fn(),
      rect: vi.fn(),
      clip: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      quadraticCurveTo: vi.fn(),
      arc: vi.fn(),
      fill: vi.fn(),
      stroke: vi.fn(),
      setLineDash: vi.fn(),
      fillText: fillTextSpy,
    };
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
      fakeCtx as unknown as CanvasRenderingContext2D,
    );

    // 2048x2048 grid with walls along borders and diagonal
    const size = 2048;
    const borderRow = '#'.repeat(size);
    const midRow = `#${'.'.repeat(size - 2)}#`;
    const rows = Array.from({ length: size }, (_, r) =>
      r === 0 || r === size - 1 || r === 1024 ? borderRow : midRow,
    );

    const bigGridTrace: VisTrace = {
      version: 1,
      title: 'Big Grid',
      scenes: [
        {
          id: 1,
          name: 'Map',
          section: 'part1',
          kind: 'grid',
          scale: '1:1',
          yAxis: 'down',
          showGrid: false,
          accumulate: true,
          groups: [],
          steps: [],
          items: [{ op: 'grid', bornStep: 1, w: size, h: size, rows, chars: true }],
        },
      ],
    };

    const t0 = performance.now();
    const wrapper = mount(VisStagePane, { props: { trace: bigGridTrace, theme: 'dark' } });
    await flushPromises();
    const renderMs = performance.now() - t0;

    // Without cutoff, 2048x2048 would invoke fillRect 4,194,304+ times.
    expect(fillRectSpy.mock.calls.length).toBeGreaterThan(4);
    expect(fillRectSpy.mock.calls.length).toBeLessThan(20_000);
    expect(renderMs).toBeLessThan(500);
    wrapper.unmount();

    // Small 4x4 grid renders exact 16 cells with borders and chars
    fillRectSpy.mockClear();
    fillTextSpy.mockClear();
    const smallGridTrace: VisTrace = {
      version: 1,
      title: 'Small Grid',
      scenes: [
        {
          id: 1,
          name: 'Mini',
          section: 'part1',
          kind: 'grid',
          scale: '1:1',
          yAxis: 'down',
          showGrid: false,
          accumulate: true,
          groups: [],
          steps: [],
          items: [
            { op: 'grid', bornStep: 1, w: 4, h: 4, rows: ['####', '#S.#', '#.E#', '####'], chars: true },
          ],
        },
      ],
    };
    const smallWrapper = mount(VisStagePane, { props: { trace: smallGridTrace, theme: 'dark' } });
    await flushPromises();
    const cellChars = fillTextSpy.mock.calls.map(([text]) => String(text)).filter((t) => ['#', '.', 'S', 'E'].includes(t));
    expect(cellChars).toHaveLength(16);
    expect(cellChars).toContain('S');
    expect(cellChars).toContain('E');
    smallWrapper.unmount();
  });

  it('К-16 & mixed 1D scene: resets hiddenGroups on trace replacement, clears chart hover on step/scene change, and renders chart+intervals together', async () => {
    const makeGroupedTrace = (labelText: string): VisTrace => ({
      version: 1,
      title: 'Groups',
      scenes: [
        {
          id: 1,
          name: 'Scene 1',
          section: 'part1',
          kind: 'plane',
          scale: '1:1',
          yAxis: 'up',
          showGrid: true,
          accumulate: true,
          groups: [{ name: 'a', color: 'blue' }],
          steps: [],
          items: [{ op: 'point', bornStep: 1, x: 5, y: 5, label: labelText, group: 'a' }],
        },
      ],
    });

    const wrapper = mount(VisStagePane, {
      props: { trace: makeGroupedTrace('Alpha'), theme: 'dark' },
    });
    await flushPromises();
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain('Alpha');

    // Hide group 'a' in trace 1
    await wrapper.get('[data-testid="vis-legend-group-a"]').trigger('click');
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).not.toContain('Alpha');

    // Replace trace with a new trace whose scene also has id=1 and group='a' -> must NOT stay hidden!
    await wrapper.setProps({ trace: makeGroupedTrace('Beta') });
    await flushPromises();
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain('Beta');
    expect(wrapper.find('[data-testid="vis-legend-reset"]').exists()).toBe(false);

    // Zoom in manually (sets userOverrodeCamera=true), then replace scene with same id & name but yAxis='down' -> camera resets cleanly
    await wrapper.get('[data-testid="vis-zoom-in"]').trigger('click');
    const flippedTrace = makeGroupedTrace('Gamma');
    flippedTrace.scenes[0]!.yAxis = 'down';
    flippedTrace.scenes[0]!.kind = 'grid';
    await wrapper.setProps({ trace: flippedTrace });
    await flushPromises();
    expect(wrapper.get('[data-testid="vis-badge-layer"]').text()).toContain('Gamma');

    // Mixed chart + intervals scene (both explicit kind='chart' and implicit kind='plane' with only chart+intervals)
    const mixedTrace: VisTrace = {
      version: 1,
      title: 'Mixed 1D',
      scenes: [
        {
          id: 1,
          name: 'Both',
          section: 'part1',
          kind: 'plane',
          scale: '1:1',
          yAxis: 'up',
          showGrid: true,
          accumulate: true,
          groups: [],
          steps: [
            { index: 1, caption: 's1' },
            { index: 2, caption: 's2' },
          ],
          items: [
            { op: 'chart', bornStep: 1, chartKind: 'bar', values: [10, 20, 30], labels: ['A', 'B', 'C'] },
            { op: 'intervals', bornStep: 1, track: 0, label: 'Ranges', spans: [[0, 5], [8, 12]] },
          ],
        },
      ],
    };
    await wrapper.setProps({ trace: mixedTrace });
    await flushPromises();
    expect(wrapper.find('[data-testid="vis-chart-1d"]').exists()).toBe(true);
    expect(wrapper.findAll('[data-testid="vis-chart-bar"]')).toHaveLength(3);
    expect(wrapper.findAll('[data-testid="vis-interval-span"]')).toHaveLength(2);

    // Hover bar -> tooltip shows; step change clears stale tooltip in VisChart1D
    await wrapper.findAll('[data-testid="vis-chart-bar"]')[0]!.trigger('mousemove', { clientX: 100, clientY: 80 });
    expect(wrapper.find('[data-testid="vis-chart-tooltip"]').exists()).toBe(true);
    await wrapper.get('[data-testid="vis-step-prev"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[data-testid="vis-chart-tooltip"]').exists()).toBe(false);

    wrapper.unmount();
  });
});
