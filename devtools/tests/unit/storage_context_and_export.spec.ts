import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { flushPromises, mount } from '@vue/test-utils';
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { ChromeAocPageClient } from '@/adapters/chromeAocPageClient';
import { ChromeStorageVault, InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import { check_program, initSync } from '@/adapters/wasm-pkg/aoclang_wasm';
import StudioApp from '@/components/StudioApp.vue';
import { canEmbedInRustBraces, formatRustDayFile } from '@/composables/useStudioState';
import { OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import { CheckResultSchema, type SuiteTestCaseInput } from '@/core/domain/schemas';
import { DomPuzzleExtractor } from '@/core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '@/core/extractor/testExtractor';
import type { IStorageVault, IWasmRunner, SuiteRunHandlers } from '@/core/ports';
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

function makeStubWasm(
  onRun?: (
    blockName: string,
    source: string,
    cases: SuiteTestCaseInput[],
    handlers?: SuiteRunHandlers,
  ) => Promise<{
    check: { ok: boolean; diagnostics: []; generated_rust: string };
    results: never[];
    cancelled: boolean;
  }>,
): IWasmRunner {
  return {
    init: vi.fn(async () => undefined),
    lint: vi.fn(async (blockName) => ({
      ok: true,
      block_name: blockName,
      diagnostics: [],
      warnings: [],
      symbols: [],
    })),
    check: vi.fn(async () => ({
      ok: true,
      diagnostics: [],
      warnings: [],
      generated_rust: 'fn main() {}',
    })),
    runSuite: vi.fn(async (blockName, source, cases, handlers) => {
      if (onRun) return onRun(blockName, source, cases, handlers);
      return {
        check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
        results: [],
        cancelled: false,
      };
    }),
    kill: vi.fn(),
    dispose: vi.fn(),
  };
}

function mountStudio(opts: {
  vault: IStorageVault;
  pageClient: MockAocPageClient;
  wasmRunner?: IWasmRunner;
}) {
  const wasm = opts.wasmRunner ?? makeStubWasm();
  const wrapper = mount(StudioApp, {
    global: {
      provide: {
        [EXTRACTOR_KEY as symbol]: new DomPuzzleExtractor(),
        [PURIFIER_KEY as symbol]: new DeterministicBriefPurifier(),
        [TRANSLATOR_KEY as symbol]: new FallbackGlossaryTranslator(),
        [ADVISOR_KEY as symbol]: new OfflineAlgorithmAdvisor(),
        [WASM_RUNNER_KEY as symbol]: wasm,
        [PAGE_CLIENT_KEY as symbol]: opts.pageClient,
        [VAULT_KEY as symbol]: opts.vault,
        [HARNESS_CLIENT_KEY as symbol]: opts.pageClient,
      },
    },
  });
  return { wrapper, wasm };
}

describe('А1 & Б12: Atomic Per-Day Storage, Legacy Fallback, Dirty Save Queue & Quota Eviction', () => {
  it('exports a standalone Core program',()=>{
    expect(formatRustDayFile('day01','fn main():\\n    pass','core')).toContain('program! { day01');
  });

  it('saves concurrent edits from two open panels on Day 1 and Day 2 without clobbering each other', async () => {
    const rawChromeStore: Record<string, unknown> = {};
    const prevChrome = (globalThis as Record<string, unknown>).chrome;
    (globalThis as Record<string, unknown>).chrome = {
      storage: {
        local: {
          get: vi.fn(async (key: string | null) =>
            key === null ? { ...rawChromeStore } : { [key]: rawChromeStore[key] },
          ),
          set: vi.fn(async (items: Record<string, unknown>) => {
            Object.assign(rawChromeStore, items);
          }),
          remove: vi.fn(async (key: string) => {
            delete rawChromeStore[key];
          }),
        },
      },
    };

    try {
      const vault1 = new ChromeStorageVault();
      const vault2 = new ChromeStorageVault();

      // Simulate two panels concurrently writing Day 1 and Day 2 solutions
      await Promise.all([
        vault1.setRecord('code', '2026-01', 'part1:\n    print(111)'),
        vault2.setRecord('code', '2026-02', 'part1:\n    print(222)'),
      ]);

      expect(await vault1.getRecord('code', '2026-01')).toBe('part1:\n    print(111)');
      expect(await vault1.getRecord('code', '2026-02')).toBe('part1:\n    print(222)');
      expect(rawChromeStore['code:2026-01']).toBe('part1:\n    print(111)');
      expect(rawChromeStore['code:2026-02']).toBe('part1:\n    print(222)');
      expect(rawChromeStore.codeByDay).toBeUndefined();
    } finally {
      (globalThis as Record<string, unknown>).chrome = prevChrome;
    }
  });

  it('transparently reads legacy monolithic maps and lazily migrates on write without writing back', async () => {
    const vault = new InMemoryStorageVault();
    await vault.set('codeByDay', { '2026-03': 'part1:\n    print(1)' });
    await vault.set('dayTitlesByKey', { '2026-03': 'Legacy Title' });
    await vault.set('personalInputByKey', { 'u1:2026:3': 'legacy-input' });

    expect(await vault.getRecord('code', '2026-03')).toBe('part1:\n    print(1)');
    expect(await vault.getRecord('dayTitle', '2026-03')).toBe('Legacy Title');
    expect(await vault.getRecord('personalInput', 'u1:2026:3')).toBe('legacy-input');

    // Write new granular code record -> monolithic map stays untouched, new read sees updated value
    await vault.setRecord('code', '2026-03', 'part1:\n    print(2)');
    expect(await vault.getRecord('code', '2026-03')).toBe('part1:\n    print(2)');
    expect((await vault.get('codeByDay'))?.['2026-03']).toBe('part1:\n    print(1)');
  });

  it('keeps unsaved edits queued on transient storage.set failure, aborts navigation, shows retry banner, and persists on retry (Б12)', async () => {
    const innerVault = new InMemoryStorageVault();
    let failNextCodeSave = true;
    const flakyVault: IStorageVault = {
      get: (k) => innerVault.get(k),
      set: (k, v) => innerVault.set(k, v),
      getRecord: (ns, id) => innerVault.getRecord(ns, id),
      removeRecord: (ns, id) => innerVault.removeRecord(ns, id),
      listRecordIds: (ns) => innerVault.listRecordIds(ns),
      setRecord: async (ns, id, val) => {
        if (ns === 'code' && failNextCodeSave) {
          throw new Error('QUOTA_BYTES quota exceeded');
        }
        return innerVault.setRecord(ns, id, val);
      },
    };

    const mockClient = new MockAocPageClient('2026-day3');
    const { wrapper } = mountStudio({ vault: flakyVault, pageClient: mockClient });
    await flushPromises();

    // Edit Day 3 code via template insert (sets dirtyCodeByDay['2026-03'])
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="insert-template-tpl-sparse-vec2d"]')
      .trigger('click');

    // Attempt to switch to Day 1 while storage is failing -> must abort navigation & show saveError banner
    await wrapper.get('[data-testid="day-trigger"]').trigger('click');
    await flushPromises();
    await wrapper.get('[data-testid="day-option-1"]').trigger('click');
    await flushPromises();

    expect(mockClient.lastNavigatedTarget).toBeNull();
    expect(wrapper.find('[data-testid="save-error-banner"]').exists()).toBe(true);
    expect(wrapper.find('[data-testid="retry-save-btn"]').exists()).toBe(true);
    expect(await innerVault.getRecord('code', '2026-03')).toBeUndefined();

    // Storage recovers -> retry button saves draft and clears banner
    failNextCodeSave = false;
    await wrapper.get('[data-testid="retry-save-btn"]').trigger('click');
    await flushPromises();

    expect(wrapper.find('[data-testid="save-error-banner"]').exists()).toBe(false);
    expect(await innerVault.getRecord('code', '2026-03')).toContain('is_square');

    // Subsequent day switch succeeds cleanly (re-open dropdown since previous click closed it)
    await wrapper.get('[data-testid="day-trigger"]').trigger('click');
    await flushPromises();
    await wrapper.get('[data-testid="day-option-1"]').trigger('click');
    await flushPromises();
    expect(mockClient.lastNavigatedTarget?.day).toBe(1);

    wrapper.unmount();
  });

  it('Н-24: allows continuing without saving when storage quota stays permanently full', async () => {
    const innerVault = new InMemoryStorageVault();
    const brokenVault: IStorageVault = {
      get: (k) => innerVault.get(k),
      set: (k, v) => innerVault.set(k, v),
      getRecord: (ns, id) => innerVault.getRecord(ns, id),
      removeRecord: (ns, id) => innerVault.removeRecord(ns, id),
      listRecordIds: (ns) => innerVault.listRecordIds(ns),
      setRecord: async (ns, id, val) => {
        if (ns === 'code') {
          throw new Error('QUOTA_BYTES quota exceeded');
        }
        return innerVault.setRecord(ns, id, val);
      },
    };

    const mockClient = new MockAocPageClient('2026-day3');
    const { wrapper } = mountStudio({ vault: brokenVault, pageClient: mockClient });
    await flushPromises();

    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="insert-template-tpl-sparse-vec2d"]')
      .trigger('click');

    // Attempt switching to Day 1 -> blocked by permanent quota failure
    await wrapper.get('[data-testid="day-trigger"]').trigger('click');
    await flushPromises();
    await wrapper.get('[data-testid="day-option-1"]').trigger('click');
    await flushPromises();

    expect(mockClient.lastNavigatedTarget).toBeNull();
    expect(wrapper.find('[data-testid="discard-save-btn"]').exists()).toBe(true);

    // Clicking "Продолжить без сохранения" drops the blocked draft and completes navigation to Day 1
    await wrapper.get('[data-testid="discard-save-btn"]').trigger('click');
    await flushPromises();

    expect(wrapper.find('[data-testid="save-error-banner"]').exists()).toBe(false);
    expect(mockClient.lastNavigatedTarget?.day).toBe(1);
    wrapper.unmount();
  });

  it('evicts oldest cached personal inputs on quota error without failing fetchPersonalInput', async () => {
    const store = new Map<string, unknown>();
    let rejectFirstWrite = true;
    const quotaVault: IStorageVault = {
      get: async (k) => store.get(String(k)) as never,
      set: async (k, v) => {
        store.set(String(k), v);
      },
      getRecord: async (ns, id) => store.get(`${ns}:${id}`) as never,
      removeRecord: async (ns, id) => {
        store.delete(`${ns}:${id}`);
      },
      listRecordIds: async (ns) =>
        Array.from(store.keys())
          .filter((k) => k.startsWith(`${ns}:`))
          .map((k) => k.slice(ns.length + 1)),
      setRecord: async (ns, id, val) => {
        if (ns === 'personalInput' && rejectFirstWrite) {
          rejectFirstWrite = false;
          throw new Error('QUOTA_BYTES quota exceeded');
        }
        store.set(`${ns}:${id}`, val);
      },
    };
    store.set('personalInput:u1:2026:1', 'old-input-1');
    store.set('personalInputOrder', ['u1:2026:1']);

    const prevChrome = (globalThis as Record<string, unknown>).chrome;
    (globalThis as Record<string, unknown>).chrome = {
      devtools: { inspectedWindow: { tabId: 42 } },
      runtime: {
        id: 'test-ext',
        sendMessage: vi.fn(async () => ({ ok: true, data: 'fresh-input-3' })),
      },
    };

    try {
      const client = new ChromeAocPageClient(quotaVault);
      const fetched = await client.fetchPersonalInput('u1', 2026, 3);
      expect(fetched).toBe('fresh-input-3');
      expect(store.has('personalInput:u1:2026:1')).toBe(false);
      expect(store.get('personalInput:u1:2026:3')).toBe('fresh-input-3');
      client.dispose();
    } finally {
      (globalThis as Record<string, unknown>).chrome = prevChrome;
    }
  });

  it('updates submittedAnswers in memory before storage write so storage failure never re-enables Submit', async () => {
    const innerVault = new InMemoryStorageVault();
    const failSubmitVault: IStorageVault = {
      get: (k) => innerVault.get(k),
      set: (k, v) => innerVault.set(k, v),
      getRecord: (ns, id) => innerVault.getRecord(ns, id),
      removeRecord: (ns, id) => innerVault.removeRecord(ns, id),
      setRecord: async (ns, id, val) => {
        if (ns === 'submittedAnswers') throw new Error('QUOTA_BYTES');
        return innerVault.setRecord(ns, id, val);
      },
    };
    const mockClient = new MockAocPageClient('2026-day3');
    mockClient.nextSubmitResponse = {
      ok: true,
      verdict: 'wrong',
      message: "That's not the right answer.",
    };
    const wasm = makeStubWasm(async (_b, _s, cases, handlers) => {
      const r = {
        caseId: cases[0]!.id,
        label: cases[0]!.label,
        kind: cases[0]!.kind,
        partFilter: cases[0]!.partFilter,
        status: 'done' as const,
        setupMs: 0.1,
        setupOutput: null,
        part1: { output: '999\n', answer: '999', ms: 0.1, interrupted: false },
        part2: null,
        runtimeError: null,
        runtimeErrorLine: null,
      };
      handlers?.onCaseDone?.(r);
      return {
        check: { ok: true, diagnostics: [], generated_rust: '' },
        results: [] as never[],
        cancelled: false,
      };
    });

    const { wrapper } = mountStudio({ vault: failSubmitVault, pageClient: mockClient, wasmRunner: wasm });
    await flushPromises();

    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="personal-card-run-btn"]')
      .trigger('click');
    await flushPromises();

    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]')
      .trigger('click');
    await flushPromises();

    // Even though vault.setRecord('submittedAnswers') threw, Submit MUST stay hidden!
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]').exists()).toBe(false);
    expect(wrapper.get('[data-testid="layout-wide"] [data-testid="submitted-badge-p1"]').text()).toContain(
      'Неверно',
    );
    wrapper.unmount();
  });
});

describe('А2 & NEW-D3: Immutable PuzzleContext Across Async Flows & No Cross-Day Translation Bleed', () => {
  it('discards delayed Day 3 personal input fetch when user switches to Day 1 mid-flight', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    let resolveDay3Input!: (val: string) => void;
    const fetchSpy = vi.spyOn(mockClient, 'fetchPersonalInput').mockImplementation(
      (_userHash, _year, day) => {
        if (day === 3) {
          return new Promise<string>((resolve) => {
            resolveDay3Input = resolve;
          });
        }
        return Promise.resolve('day1-input\n');
      },
    );
    const wasm = makeStubWasm();
    const { wrapper } = mountStudio({ vault, pageClient: mockClient, wasmRunner: wasm });
    await flushPromises();

    // Start running personal input on Day 3 (suspends on fetchPersonalInput)
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="run-personal-btn"]')
      .trigger('click');
    expect(fetchSpy).toHaveBeenCalledWith(expect.any(String), 2026, 3);

    // Switch immediately to Day 1 before Day 3 input resolves
    mockClient.selectScenario('2026-day1');
    await flushPromises();

    // Now resolve Day 3's stale input -> must be completely ignored!
    resolveDay3Input('STALE_DAY3_INPUT');
    await flushPromises();

    expect(wasm.runSuite).not.toHaveBeenCalled();
    expect(wrapper.find('[data-testid="layout-wide"] [data-testid="personal-part1"]').exists()).toBe(false);
    // Loading state must also be cleanly reset on Day 1
    expect(
      wrapper.get('[data-testid="layout-wide"] [data-testid="personal-card-run-btn"]').text(),
    ).toBe('Запустить');

    wrapper.unmount();
  });

  it('cancels in-flight personal input fetch when user clicks Stop before WASM starts', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    let resolveInput!: (val: string) => void;
    vi.spyOn(mockClient, 'fetchPersonalInput').mockImplementation(
      () => new Promise<string>((resolve) => {
        resolveInput = resolve;
      }),
    );
    const wasm = makeStubWasm();
    const { wrapper } = mountStudio({ vault, pageClient: mockClient, wasmRunner: wasm });
    await flushPromises();

    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="run-personal-btn"]')
      .trigger('click');
    await flushPromises();

    // Stop button is visible immediately during personalInput fetch!
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="kill-run-btn"]')
      .trigger('click');
    await flushPromises();

    resolveInput('LATE_INPUT');
    await flushPromises();

    expect(wasm.runSuite).not.toHaveBeenCalled();
    wrapper.unmount();
  });

  it('clears translatedBlocks immediately when switching days and scopes ArticleBlock.id by year-day (NEW-D3)', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    let resolveDay1Translate!: (val: string) => void;
    let callCount = 0;

    const slowTranslator = {
      id: 'slow-test',
      getProgress: async () => ({
        availability: 'ready' as const,
        downloadPercent: 100,
        engineLabel: 'Test Translator',
      }),
      ensureReady: async () => ({
        availability: 'ready' as const,
        downloadPercent: 100,
        engineLabel: 'Test Translator',
      }),
      translateBlock: async (blk: { id: string; html: string; text: string }) => {
        callCount += 1;
        if (blk.id.startsWith('2026-3-')) {
          return {
            blockId: blk.id,
            originalHtml: blk.html,
            originalText: blk.text,
            translatedHtml: `РУССКИЙ_ДЕНЬ_3:${blk.id}`,
            translatedText: `РУССКИЙ_ДЕНЬ_3:${blk.id}`,
            engine: 'chrome-builtin' as const,
            glossaryHits: [],
          };
        }
        const text = await new Promise<string>((resolve) => {
          resolveDay1Translate = resolve;
        });
        return {
          blockId: blk.id,
          originalHtml: blk.html,
          originalText: blk.text,
          translatedHtml: text,
          translatedText: text,
          engine: 'chrome-builtin' as const,
          glossaryHits: [],
        };
      },
    };

    const wrapper = mount(StudioApp, {
      global: {
        provide: {
          [EXTRACTOR_KEY as symbol]: new DomPuzzleExtractor(),
          [PURIFIER_KEY as symbol]: new DeterministicBriefPurifier(),
          [TRANSLATOR_KEY as symbol]: slowTranslator,
          [ADVISOR_KEY as symbol]: new OfflineAlgorithmAdvisor(),
          [WASM_RUNNER_KEY as symbol]: makeStubWasm(),
          [PAGE_CLIENT_KEY as symbol]: mockClient,
          [VAULT_KEY as symbol]: vault,
          [HARNESS_CLIENT_KEY as symbol]: mockClient,
        },
      },
    });
    await flushPromises();

    const briefPane = wrapper.get('[data-testid="layout-wide"] [data-testid="brief-pane"]');
    expect(briefPane.text()).toContain('РУССКИЙ_ДЕНЬ_3:2026-3-p1-b2');
    expect(callCount).toBeGreaterThan(0);

    // Switch to Day 1 while Day 1 translation is still pending -> Day 3 Russian text MUST NOT bleed!
    mockClient.selectScenario('2026-day1');
    await flushPromises();
    expect(briefPane.text()).not.toContain('РУССКИЙ_ДЕНЬ_3');
    expect(briefPane.find('[data-block-id^="2026-1-"]').exists()).toBe(true);

    resolveDay1Translate?.('РУССКИЙ_ДЕНЬ_1');
    await flushPromises();
    wrapper.unmount();
  });

  it('Н-17 (Studio): drops stale personal inputs across rapid Day 3 -> Day 1 -> Day 2 switches and userHash changes on the same day', async () => {
    const vault = new InMemoryStorageVault();
    const mockClient = new MockAocPageClient('2026-day3');
    const externalListeners: Array<(snap: Awaited<ReturnType<MockAocPageClient['getSnapshot']>>) => void> = [];
    const origOnSnapshot = mockClient.onSnapshotChanged.bind(mockClient);
    vi.spyOn(mockClient, 'onSnapshotChanged').mockImplementation((listener) => {
      externalListeners.push(listener);
      return origOnSnapshot(listener);
    });
    const emitExternal = (snap: Awaited<ReturnType<MockAocPageClient['getSnapshot']>>) => {
      for (const fn of externalListeners) fn(snap);
    };

    let resolveDay3!: (val: string) => void;
    let resolveDay1!: (val: string) => void;
    let resolveUserA!: (val: string) => void;

    vi.spyOn(mockClient, 'fetchPersonalInput').mockImplementation((userHash, _year, day) => {
      if (day === 3) {
        return new Promise<string>((resolve) => {
          resolveDay3 = resolve;
        });
      }
      if (day === 1) {
        return new Promise<string>((resolve) => {
          resolveDay1 = resolve;
        });
      }
      if (userHash === 'user-a') {
        return new Promise<string>((resolve) => {
          resolveUserA = resolve;
        });
      }
      return Promise.resolve(`input-${userHash}-day${day}\n`);
    });

    const wasm = makeStubWasm();
    const { wrapper } = mountStudio({ vault, pageClient: mockClient, wasmRunner: wasm });
    await flushPromises();

    // Rapid double switch: start fetch on Day 3 -> switch to Day 1 & start fetch -> switch to Day 2
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="run-personal-btn"]')
      .trigger('click');
    mockClient.selectScenario('2026-day1');
    await flushPromises();
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="run-personal-btn"]')
      .trigger('click');

    // Emit Day 2 snapshot with user-a
    const day1Snap = await mockClient.getSnapshot();
    const day2UserA = {
      ...day1Snap,
      url: 'https://adventofcode.com/2026/day/2',
      day: 2,
      title: 'Day 2',
      userHash: 'user-a',
      userLabel: 'Alice',
    };
    emitExternal(day2UserA);
    await flushPromises();

    // Resolve stale Day 3 & Day 1 inputs -> must NOT run on Day 2!
    resolveDay3('STALE_DAY3');
    resolveDay1('STALE_DAY1');
    await flushPromises();
    expect(wasm.runSuite).not.toHaveBeenCalled();

    // Start personal fetch for user-a on Day 2, then switch to user-b on the SAME (2026, day 2)
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="run-personal-btn"]')
      .trigger('click');
    emitExternal({
      ...day2UserA,
      userHash: 'user-b',
      userLabel: 'Bob',
    });
    await flushPromises();

    // Resolve user-a's input -> must NOT bleed into user-b!
    resolveUserA('SECRET_ALICE_INPUT');
    await flushPromises();
    expect(wasm.runSuite).not.toHaveBeenCalled();

    wrapper.unmount();
  });
});

describe('А9: formatRustDayFile & canEmbedInRustBraces Raw-String Fallback', () => {
  beforeAll(() => {
    const wasmPath = resolve(__dirname, '../../public/wasm/aoclang_wasm_bg.wasm');
    initSync({ module: readFileSync(wasmPath) });
  });

  it('keeps braces for valid Rust-lexable aoclang code and falls back to raw strings for incompatible syntax', () => {
    const clean = `common:\n    xs = input().nums()\n\npart1:\n    print(sum(xs))`;
    expect(canEmbedInRustBraces(clean)).toBe(true);
    expect(formatRustDayFile('day01', clean)).toContain('aoc! { day01 {');

    // Single-char `'#'` is valid Rust char literal -> braces OK
    expect(canEmbedInRustBraces(`part1:\n    print('#')`)).toBe(true);

    // Multi-char single-quoted string -> MUST use raw string r#"..."#
    const sqMulti = `part1:\n    print('hello')`;
    expect(canEmbedInRustBraces(sqMulti)).toBe(false);
    const exportedMulti = formatRustDayFile('day03', sqMulti);
    expect(exportedMulti).toContain('aoc! { day03 r#"');
    expect(exportedMulti).toContain('"# }');

    // Real aoclang WASM compiler parses our exported raw-string Rust file cleanly!
    const chk = CheckResultSchema.parse(JSON.parse(check_program('day03', exportedMulti)));
    expect(chk.ok).toBe(true);

    // Empty single-quoted string, \x80 escape, `/*`, unbalanced bracket, and embedded `"#`
    expect(canEmbedInRustBraces(`part1:\n    s = ''`)).toBe(false);
    expect(canEmbedInRustBraces(`part1:\n    s = "\\x80"`)).toBe(false);
    expect(canEmbedInRustBraces(`part1:\n    x = 1 /* 2`)).toBe(false);
    expect(canEmbedInRustBraces(`part1:\n    x = (1 + 2`)).toBe(false);

    // Collision-free `#` fence count + CRLF normalization
    const withHashQuote = `part1:\r\n    s = 'a"#b'\r\n    print(s)`;
    const exportedHash = formatRustDayFile('day04', withHashQuote);
    expect(exportedHash).not.toContain('\r');
    expect(exportedHash).toContain('aoc! { day04 r##"');
    expect(exportedHash).toContain('"## }');
    const chkHash = CheckResultSchema.parse(JSON.parse(check_program('day04', exportedHash)));
    expect(chkHash.ok).toBe(true);
  });
});
