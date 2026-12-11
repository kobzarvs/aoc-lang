import { CompletionContext } from '@codemirror/autocomplete';
import { EditorState } from '@codemirror/state';
import { flushPromises, mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import StudioApp from '@/components/StudioApp.vue';
import { OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import { DomPuzzleExtractor } from '@/core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '@/core/extractor/testExtractor';
import type { IWasmRunner } from '@/core/ports';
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
import { aoclangCompletionSource } from '@/editor/aoclangCompletion';
import { resolveHoverInfo } from '@/editor/aoclangHover';
import { aoclangLanguage } from '@/editor/aoclangLanguage';
import { computeDiagnosticRange } from '@/editor/diagnosticRange';
import {
  findMemberDocForType,
  getMembersForType,
  isInsideCommentOrString,
  parseAocType,
  resolveReceiverType,
} from '@/editor/typeResolver';

function completeAt(codeWithCaret: string, explicit = false) {
  const pos = codeWithCaret.indexOf('¦');
  if (pos < 0) throw new Error('Missing ¦ caret');
  const doc = codeWithCaret.slice(0, pos) + codeWithCaret.slice(pos + 1);
  const state = EditorState.create({ doc });
  return aoclangCompletionSource(new CompletionContext(state, pos, explicit), () => []);
}

function labelsOf(res: ReturnType<typeof completeAt>): string[] {
  return res ? res.options.map((o) => o.label) : [];
}

describe('TypeResolver & CodeMirror Language Regressions (Dedup, Match, Parity, Strings, Floats)', () => {
  it('deduplicates unknown-receiver dot completion to exactly 158 unique names and merges findMemberDocForType', () => {
    const unknown = getMembersForType({ kind: 'Unknown' });
    const names = unknown.members.map((m) => m.doc.name);
    expect(names).toHaveLength(158);
    expect(new Set(names).size).toBe(158);

    // Multi-receiver methods preserve overload details and are found via findMemberDocForType
    const findDoc = findMemberDocForType({ kind: 'Unknown' }, 'find');
    expect(findDoc).not.toBeNull();
    expect(findDoc!.doc.summaryRu).toContain('List');
    expect(findDoc!.doc.summaryRu).toContain('Str');
    expect(findDoc!.doc.summaryRu).toContain('Grid');

    // Uncalled fn param `fn foo(x): x.` produces 158 unique completion items
    const res = completeAt('common:\n    fn foo(x):\n        x.¦');
    expect(res?.options).toHaveLength(158);
    expect(new Set(labelsOf(res)).size).toBe(158);
  });

  it('infers pattern bindings in indented match, assigned match, piped match, parse(), list rest, and brace match', () => {
    // Indented `case (a, b):`
    const indentedCase = completeAt(
      'part1:\n    pt = ("hi", [1, 2])\n    match pt:\n        case (a, b):\n            a.¦',
    );
    expect(labelsOf(indentedCase)).toEqual(expect.arrayContaining(['strip', 'split', 'upper']));
    expect(labelsOf(indentedCase)).not.toContain('append');

    // Same-line arrow arm `(a, b) => b.`
    const arrowArm = completeAt(
      'part1:\n    pt = ("hi", [1, 2])\n    res = match pt:\n        (a, b) => b.¦',
    );
    expect(labelsOf(arrowArm)).toEqual(expect.arrayContaining(['append', 'pop', 'sorted']));
    expect(labelsOf(arrowArm)).not.toContain('strip');

    // `parse("...", (k, v))` inside match arm
    const parseArm = completeAt(
      'part1:\n    line = "abc:42"\n    match line:\n        case parse("{word}:{int}", (k, v)) => k.¦',
    );
    expect(labelsOf(parseArm)).toContain('upper');

    // List pattern `[h, ..t]`
    const listPat = completeAt(
      'part1:\n    words = input().words()\n    match words:\n        [h, ..t] => t.¦',
    );
    expect(labelsOf(listPat)).toContain('append');

    // Piped match `pts |>> match:`
    const pipedMatch = completeAt(
      'part1:\n    pts = [("ok", 1)]\n    pts |>> match:\n        (name, _) => name.¦',
    );
    expect(labelsOf(pipedMatch)).toContain('starts');

    // Brace match `match pt { (a, b) => a. }`
    const braceMatch = completeAt(
      'part1:\n    pt = ("hi", 5)\n    x = match pt { (a, b) => a.¦ }',
    );
    expect(labelsOf(braceMatch)).toContain('strip');
  });

  it('infers List.fold, List.reduce, Set.reduce, scan(init), single-quoted strings, scientific floats, and Never', () => {
    expect(labelsOf(completeAt('part1:\n    xs = [1, 2]\n    s = xs.fold("", (a, x) => a)\n    s.¦'))).toContain(
      'upper',
    );
    expect(
      labelsOf(completeAt('part1:\n    xs = [1, 2]\n    s = xs.reduce((a, x) => a, "")\n    s.¦')),
    ).toContain('upper');
    expect(
      labelsOf(completeAt('part1:\n    xs = {1, 2}\n    s = xs.reduce((a, x) => a, "")\n    s.¦')),
    ).toContain('upper');
    const scanRes = completeAt('part1:\n    xs = [1, 2]\n    ys = xs.scan("", (a, x) => a)\n    ys.¦');
    expect(scanRes?.options.find((o) => o.label === 'pop')?.detail).toBe('([idx]) -> Str');

    // Single-quoted strings
    expect(labelsOf(completeAt("part1:\n    'a b'.¦"))).toContain('split');
    expect(completeAt("part1:\n    s = 'x.¦'")).toBeNull();
    expect(isInsideCommentOrString("part1:\n    s = '// not comment'\n    s.", 38)).toBe(false);

    // Scientific float literal `2e9` has no Int dot-methods
    expect(completeAt('part1:\n    x = 2e9\n    x.¦')).toBeNull();

    // `Never` parses cleanly and has no dot methods; `None` is NOT a builtin const
    expect(parseAocType('Never')).toEqual({ kind: 'Never' });
    expect(getMembersForType({ kind: 'Never' }).members).toEqual([]);
    expect(resolveHoverInfo('part1:\n    x = None\n', 16, [])).toBeNull();
  });

  it('infers Bits property .empty (not method), Bits shifts, compound bitmask ops, and Bits iteration/comprehensions', () => {
    const scope = { section: 'part1' as const, fnName: null };
    const baseSrc = [
      'part1:',
      '    a = Bits([1, 2])',
      '    b = Bits([2, 3])',
      '    m = Bits([0, 4])',
      '    s = u128(1)',
      '    x = 1',
      '',
    ].join('\n');
    const pos = baseSrc.length;

    // `empty` is a field (`Bool`), NOT a method (`m.empty()` -> `Unknown`)
    expect(resolveReceiverType(baseSrc, pos, 'm.empty', [], scope)).toEqual({ kind: 'Bool' });
    expect(resolveReceiverType(baseSrc, pos, 'm.empty()', [], scope)).toEqual({ kind: 'Unknown' });
    expect(resolveReceiverType(baseSrc, pos, 'm |> empty', [], scope)).toEqual({ kind: 'Bool' });
    expect(resolveReceiverType(baseSrc, pos, 'm |> empty()', [], scope)).toEqual({ kind: 'Unknown' });

    // `Bits` shifts (`<<` and `>>`) preserve `Bits` even with `Int` or sized-int RHS (`u128`)
    expect(resolveReceiverType(baseSrc, pos, '(m << 1)', [], scope)).toEqual({ kind: 'Bits' });
    expect(resolveReceiverType(baseSrc, pos, '(m >> 1)', [], scope)).toEqual({ kind: 'Bits' });
    expect(resolveReceiverType(baseSrc, pos, '(m << s)', [], scope)).toEqual({ kind: 'Bits' });
    expect(resolveReceiverType(baseSrc, pos, '(m << u128(2))', [], scope)).toEqual({ kind: 'Bits' });
    expect(resolveReceiverType(baseSrc, pos, '((a & b) << 1) | (a -- b)', [], scope)).toEqual({
      kind: 'Bits',
    });

    // Sibling integer shifts preserve LHS integer type
    expect(resolveReceiverType(baseSrc, pos, '1 << u8(2)', [], scope)).toEqual({ kind: 'Int' });
    expect(resolveReceiverType(baseSrc, pos, 'u32(1) << 2', [], scope)).toEqual({ kind: 'u32' });

    // Dot completion on shifted compound bitmask offers `Bits` members
    const shiftedCompletion = completeAt(
      'part1:\n    a = Bits([1])\n    b = Bits([2])\n    next = ((a & b) << 1) | (a -- b)\n    next.¦',
    );
    expect(labelsOf(shiftedCompletion)).toEqual(
      expect.arrayContaining(['empty', 'overlaps', 'with_bit', 'count', 'first', 'bits']),
    );

    // `for` loops over `Bits` bind element `i: Int` (and `(idx, bit): (Int, Int)`)
    const forSrc = 'part1:\n    m = Bits([1, 3, 5])\n    for i in m:\n        i';
    expect(resolveReceiverType(forSrc, forSrc.length, 'i', [], scope)).toEqual({ kind: 'Int' });
    const forEnumSrc = 'part1:\n    m = Bits([1, 3, 5])\n    for idx, bit in m:\n        bit';
    expect(resolveReceiverType(forEnumSrc, forEnumSrc.length, 'idx', [], scope)).toEqual({
      kind: 'Int',
    });
    expect(resolveReceiverType(forEnumSrc, forEnumSrc.length, 'bit', [], scope)).toEqual({
      kind: 'Int',
    });
    expect(labelsOf(completeAt('part1:\n    m = Bits([1, 3])\n    for i in m:\n        i.¦'))).toContain(
      'chr',
    );

    // List, Set, Dict, and multi-clause comprehensions over `Bits` bind `i: Int`
    expect(resolveReceiverType(baseSrc, pos, '[i for i in m]', [], scope)).toEqual({
      kind: 'List',
      item: { kind: 'Int' },
    });
    expect(resolveReceiverType(baseSrc, pos, '{i for i in m}', [], scope)).toEqual({
      kind: 'Set',
      item: { kind: 'Int' },
    });
    expect(resolveReceiverType(baseSrc, pos, '{i: 1 for i in m}', [], scope)).toEqual({
      kind: 'Dict',
      key: { kind: 'Int' },
      value: { kind: 'Int' },
    });
    expect(resolveReceiverType(baseSrc, pos, '[(i, j) for i in a for j in b]', [], scope)).toEqual({
      kind: 'List',
      item: { kind: 'Tuple', items: [{ kind: 'Int' }, { kind: 'Int' }] },
    });
  });

  it('tokenizes single-quoted strings, resets unclosed string at EOL, handles 2e9, restricts `use`, and drops block comments', () => {
    const parser = aoclangLanguage.parser;
    const state = EditorState.create({
      doc: [
        'use aoclang::aoc;',
        'part1:',
        "    a = 'hello'",
        '    b = "unclosed',
        '    c = 2e9',
        '    use = None',
      ].join('\n'),
      extensions: [aoclangLanguage],
    });
    expect(parser).toBeDefined();
    // Language data must NOT define block comment tokens
    const langData = state.languageDataAt<{ line?: string; block?: unknown }>('commentTokens', 0);
    expect(langData[0]?.line).toBe('//');
    expect(langData[0]?.block).toBeUndefined();

    // Inspect syntax tree tokens on line 5 (`c = 2e9`) — must NOT be tokenized as string!
    const line5Pos = state.doc.line(5).from + 8; // `2e9`
    const tree = aoclangLanguage.parser.parse(state.doc.toString());
    const nodeAt2e9 = tree.resolveInner(line5Pos, 1);
    expect(nodeAt2e9.type.name.toLowerCase()).not.toContain('string');
    expect(nodeAt2e9.type.name.toLowerCase()).toContain('number');
    expect(state.doc.sliceString(nodeAt2e9.from, nodeAt2e9.to)).toBe('2e9');

    // Line 3 `'hello'` tokenized as string
    const line3QuotePos = state.doc.line(3).from + 10;
    expect(tree.resolveInner(line3QuotePos, 1).type.name.toLowerCase()).toContain('string');

    // Line 6 `use` inside section is NOT a keyword, and `None` is NOT an atom
    const line6 = state.doc.line(6);
    const useNode = tree.resolveInner(line6.from + 4, 1);
    const noneNode = tree.resolveInner(line6.from + 10, 1);
    expect(useNode.type.name.toLowerCase()).not.toContain('keyword');
    expect(noneNode.type.name.toLowerCase()).not.toContain('atom');
  });

  it('tokenizes Core keywords, excludes deferred target/own/ref/cfg, highlights ?/macros/sized types and contextual AoC headers', () => {
    const src = [
      'import ./helper',
      'pub struct Packet { v: i32, data: Bytes }',
      'pub enum Msg { Data(u8), End }',
      'impl Packet:',
      '    pub async unsafe extern "C" fn read(&mut self) -> Result<usize, str>:',
      '        let mut x: isize = 42 as isize',
      '        type ByteBuf = Bytes',
      '        when x > 0:',
      '            await step()?',
      '        Ok(x)',
      'test "smoke":',
      '    program! { module! { tests! { common = 1 } } }',
      '    target = own + ref + cfg',
      'common:',
      '    part1 = 10',
      'part2:',
      '    Err("nope")',
    ].join('\n');

    const tree = aoclangLanguage.parser.parse(src);
    const tokenNameAt = (needle: string, occ = 0): string => {
      let idx = -1;
      for (let i = 0; i <= occ; i += 1) {
        idx = src.indexOf(needle, idx + 1);
      }
      expect(idx).toBeGreaterThanOrEqual(0);
      return tree.resolveInner(idx + 1, 1).type.name.toLowerCase();
    };

    for (const kw of [
      'import',
      'pub',
      'struct',
      'enum',
      'impl',
      'async',
      'unsafe',
      'extern',
      'let',
      'mut',
      'as',
      'type',
      'when',
      'await',
      'test',
    ]) {
      expect(tokenNameAt(kw)).toContain('keyword');
    }

    // Deferred keywords must NOT be tokenized as keywords
    for (const nonKw of ['target', 'own', 'ref', 'cfg']) {
      expect(tokenNameAt(nonKw)).not.toContain('keyword');
    }

    // Sized types & Core constructors/atoms
    for (const ty of ['i32', 'Bytes', 'u8', 'usize', 'str>', 'Result', 'isize']) {
      expect(tokenNameAt(ty)).toContain('type');
    }
    expect(tokenNameAt('Ok(').toLowerCase()).toContain('atom');
    expect(tokenNameAt('Err(').toLowerCase()).toContain('atom');

    // `?` operator
    const qIdx = src.indexOf('?');
    expect(tree.resolveInner(qIdx, 1).type.name.toLowerCase()).toContain('operator');

    // Macro calls (`program!`, `module!`, `tests!`) — StreamLanguage maps `macroName` -> Lezer `meta`
    for (const mac of ['program!', 'module!', 'tests!']) {
      expect(tokenNameAt(mac)).toBe('meta');
    }

    // Contextual AoC section headers (`common:` / `part2:`) vs identifier uses (`common = 1`, `part1 = 10`)
    expect(tokenNameAt('common:\n')).toContain('keyword');
    expect(tokenNameAt('part2:\n')).toContain('keyword');
    expect(tokenNameAt('common = 1')).not.toContain('keyword');
    expect(tokenNameAt('part1 = 10')).not.toContain('keyword');
  });
});

describe('UI Regressions: Theme 3-State Cycle, Extracted Overrides, Single Editor Mount, Warnings & Splitters', () => {
  it('cycles theme auto -> opposite -> host -> auto, renders warnings, persists extracted test overrides, and mounts only 1 CodeEditor', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    const fakeWasm: IWasmRunner = {
      init: vi.fn(async () => undefined),
      lint: vi.fn(async (blockName) => ({
        ok: true,
        block_name: blockName,
        diagnostics: [],
        warnings: [
          {
            line: 2,
            col: 5,
            stage: 'infer',
            message: 'Переменная n используется с float — уточните float(n)',
          },
        ],
        symbols: [],
      })),
      check: vi.fn(async () => ({
        ok: true,
        diagnostics: [],
        warnings: [],
        generated_rust: 'fn main() {}',
      })),
      runSuite: vi.fn(async () => ({
        check: { ok: true, diagnostics: [], warnings: [], generated_rust: 'fn main() {}' },
        results: [],
        cancelled: false,
      })),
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
          [WASM_RUNNER_KEY as symbol]: fakeWasm,
          [PAGE_CLIENT_KEY as symbol]: mockClient,
          [VAULT_KEY as symbol]: vault,
          [HARNESS_CLIENT_KEY as symbol]: mockClient,
        },
      },
    });
    await flushPromises();

    // Only 1 CodeEditor is mounted (no duplicate wide + narrow CodeMirror instances!)
    expect(wrapper.findAll('[data-testid="code-editor"]')).toHaveLength(1);

    // Compiler warning pill and row rendered cleanly
    expect(wrapper.get('[data-testid="warnings-status"]').text()).toContain('1');
    expect(wrapper.get('[data-testid="warning-row"]').text()).toContain('float(n)');

    // 3-state theme toggle: initial `⚙ Авто` -> opposite -> host -> `⚙ Авто`
    const themeBtn = wrapper.get('[data-testid="theme-toggle-btn"]');
    expect(themeBtn.text()).toContain('⚙ Авто');
    const hostTheme = document.documentElement.getAttribute('data-theme');
    const oppositeTheme = hostTheme === 'dark' ? 'light' : 'dark';

    await themeBtn.trigger('click');
    await flushPromises();
    expect(document.documentElement.getAttribute('data-theme')).toBe(oppositeTheme);
    expect(await vault.get('theme')).toBe(oppositeTheme);

    await themeBtn.trigger('click');
    await flushPromises();
    expect(document.documentElement.getAttribute('data-theme')).toBe(hostTheme);
    expect(await vault.get('theme')).toBe(hostTheme);

    await themeBtn.trigger('click');
    await flushPromises();
    expect(themeBtn.text()).toContain('⚙ Авто');
    expect(await vault.get('theme')).toBe('auto');

    // SplitPane & LeftSidebar separators expose aria-valuenow/min/max and persist splitRatios
    const resizer0 = wrapper.get('[data-testid="split-resizer-0"]');
    expect(resizer0.attributes('aria-valuenow')).toBe('32');
    expect(resizer0.attributes('aria-valuemin')).toBe('18');
    await resizer0.trigger('keydown', { key: 'ArrowRight' });
    await flushPromises();
    expect(resizer0.attributes('aria-valuenow')).toBe('34');
    expect(await vault.get('splitRatios')).toEqual([34, 38, 28]);

    const leftResizer = wrapper.get('[data-testid="left-sidebar-resizer"]');
    expect(leftResizer.attributes('aria-valuenow')).toBe('56');
    await leftResizer.trigger('keydown', { key: 'ArrowDown' });
    await flushPromises();
    expect(leftResizer.attributes('aria-valuenow')).toBe('60');
    // Н-33: LeftSidebar split ratio persists to storage
    expect(await vault.get('leftSidebarSplitPct')).toBe(60);

    // Н-32: Home & End keys move both SplitPane and LeftSidebar separators to min/max bounds
    await resizer0.trigger('keydown', { key: 'End' });
    await flushPromises();
    expect(Number(resizer0.attributes('aria-valuenow'))).toBeGreaterThanOrEqual(50);
    await resizer0.trigger('keydown', { key: 'Home' });
    await flushPromises();
    expect(resizer0.attributes('aria-valuenow')).toBe('18');

    await leftResizer.trigger('keydown', { key: 'End' });
    await flushPromises();
    expect(leftResizer.attributes('aria-valuenow')).toBe('80');
    expect(await vault.get('leftSidebarSplitPct')).toBe(80);
    await leftResizer.trigger('keydown', { key: 'Home' });
    await flushPromises();
    expect(leftResizer.attributes('aria-valuenow')).toBe('20');
    expect(await vault.get('leftSidebarSplitPct')).toBe(20);

    // Playground tablist has role="tab", aria-selected, and arrow-key navigation
    const tabAoc = wrapper.get('[data-testid="tab-aoc"]');
    const tabRust = wrapper.get('[data-testid="tab-rust"]');
    expect(tabAoc.attributes('role')).toBe('tab');
    expect(tabAoc.attributes('aria-selected')).toBe('true');
    await tabAoc.trigger('keydown', { key: 'ArrowRight' });
    await flushPromises();
    expect(tabRust.attributes('aria-selected')).toBe('true');

    // Edit extracted test -> persists in `extractedOverrides:2026-03`, shows "Изменён", "Сбросить", "В свои тесты"
    await wrapper.get('[data-testid="edit-case-p1-ex1"]').trigger('click');
    const expectedInput = wrapper.get('[data-testid="test-card-p1-ex1"] input[type="text"]');
    await expectedInput.setValue('999');
    await flushPromises();

    expect(wrapper.find('[data-testid="modified-badge-p1-ex1"]').exists()).toBe(true);
    expect(await vault.getRecord('extractedOverrides', '2026-03')).toEqual({
      'p1-ex1': { expectedAnswer: '999' },
    });

    // Promote modified extracted test to custom tests
    await wrapper.get('[data-testid="promote-extracted-p1-ex1"]').trigger('click');
    await flushPromises();
    const promoted = await vault.getRecord('customTests', '2026-03');
    expect(promoted?.some((t) => t.expectedAnswer === '999')).toBe(true);

    // Reset restores original answer and removes override record
    await wrapper.get('[data-testid="reset-extracted-p1-ex1"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[data-testid="modified-badge-p1-ex1"]').exists()).toBe(false);
    expect(await vault.getRecord('extractedOverrides', '2026-03')).toBeUndefined();

    wrapper.unmount();
  });

  it('Н-30 & Н-33: narrow layout waits for nextTick on jump-to-line and preserves LeftSidebar split across tab switches', async () => {
    const prevResizeObserver = globalThis.ResizeObserver;
    const observerCallbacks: Array<(entries: Array<{ contentRect: { width: number } }>) => void> = [];
    class MockResizeObserver {
      constructor(cb: (entries: Array<{ contentRect: { width: number } }>) => void) {
        observerCallbacks.push(cb);
      }
      observe() {}
      disconnect() {}
    }
    (globalThis as unknown as Record<string, unknown>).ResizeObserver = MockResizeObserver;

    try {
      const vault = new InMemoryStorageVault();
      const mockClient = new MockAocPageClient('2026-day3');
      const wasmRunner: IWasmRunner = {
        init: vi.fn(async () => {}),
        lint: vi.fn(async () => ({
          ok: true,
          block_name: 'day03',
          diagnostics: [],
          warnings: [],
          symbols: [],
        })),
        check: vi.fn(async () => ({ ok: true, diagnostics: [], warnings: [], generated_rust: '' })),
        runSuite: vi.fn(async (_block, _src, cases, handlers) => {
          const check = { ok: true, diagnostics: [], warnings: [], generated_rust: '' };
          handlers?.onCompiled?.(check);
          const result = {
            caseId: cases[0]!.id,
            label: cases[0]!.label,
            kind: cases[0]!.kind,
            partFilter: cases[0]!.partFilter,
            status: 'error' as const,
            setupMs: 0,
            setupOutput: null,
            part1: null,
            part2: null,
            runtimeError: 'деление на ноль',
            runtimeErrorLine: 2,
          };
          handlers?.onCaseDone?.(result);
          return { check, results: [result], cancelled: false };
        }),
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
            [WASM_RUNNER_KEY as symbol]: wasmRunner,
            [PAGE_CLIENT_KEY as symbol]: mockClient,
            [VAULT_KEY as symbol]: vault,
            [HARNESS_CLIENT_KEY as symbol]: mockClient,
          },
        },
      });
      await flushPromises();

      // Switch to narrow layout (< 960px)
      for (const cb of observerCallbacks) {
        cb([{ contentRect: { width: 640 } }]);
      }
      await flushPromises();
      expect(wrapper.find('[data-testid="layout-narrow"]').exists()).toBe(true);

      // Adjust LeftSidebar split -> switch away to code -> switch back to brief -> split is preserved!
      const narrowLeftResizer = wrapper.get('[data-testid="left-sidebar-resizer"]');
      await narrowLeftResizer.trigger('keydown', { key: 'End' });
      await flushPromises();
      expect(narrowLeftResizer.attributes('aria-valuenow')).toBe('80');

      await wrapper.get('[data-testid="narrow-tab-code"]').trigger('click');
      await flushPromises();
      await wrapper.get('[data-testid="narrow-tab-brief"]').trigger('click');
      await flushPromises();
      expect(
        wrapper.get('[data-testid="left-sidebar-resizer"]').attributes('aria-valuenow'),
      ).toBe('80');

      // Switch to tests tab, trigger runtime error with line 2, click jump-to-line -> mounts code editor cleanly!
      await wrapper.get('[data-testid="narrow-tab-tests"]').trigger('click');
      await flushPromises();
      await wrapper.get('[data-testid="personal-card-run-btn"]').trigger('click');
      await flushPromises();
      const jumpBtn = wrapper.get('.runtime-err-btn');
      expect(jumpBtn.text()).toContain('деление на ноль');
      await jumpBtn.trigger('click');
      await flushPromises();
      expect(wrapper.find('[data-testid="playground-pane"]').exists()).toBe(true);
      expect(wrapper.get('[data-testid="narrow-tab-code"]').attributes('aria-selected')).toBe(
        'true',
      );

      wrapper.unmount();
    } finally {
      globalThis.ResizeObserver = prevResizeObserver;
    }
  });

  it('computes tight diagnostic underline ranges without highlighting trailing comments', () => {
    const line = '    g |> find_all(".") |> g.neighbors(it) //|>> filter(x => x != ".")';
    const base = 100;

    // Column 39 points at `it`: must highlight only `it`, never `)` or the trailing comment.
    const itRange = computeDiagnosticRange(base, line, 39);
    expect(line.slice(itRange.from - base, itRange.to - base)).toBe('it');

    // Multi-char pipe operator highlight.
    const pipeCol = line.indexOf('|>') + 1;
    const pipeRange = computeDiagnosticRange(base, line, pipeCol);
    expect(line.slice(pipeRange.from - base, pipeRange.to - base)).toBe('|>');

    // Line-level diagnostic (no column): skips indentation and strips trailing `//` comment.
    const lineRange = computeDiagnosticRange(base, line, 0);
    expect(line.slice(lineRange.from - base, lineRange.to - base)).toBe(
      'g |> find_all(".") |> g.neighbors(it)',
    );

    // Preserves `//` inside string literals while still stripping a real trailing comment.
    const urlLine = '    u = "https://example.com" // comment';
    const urlRange = computeDiagnosticRange(0, urlLine);
    expect(urlLine.slice(urlRange.from, urlRange.to)).toBe('u = "https://example.com"');
  });
});
