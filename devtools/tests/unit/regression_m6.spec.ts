import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { ChromeAocPageClient } from '@/adapters/chromeAocPageClient';
import { ChromeStorageVault, InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import { WasmWorkerRunner } from '@/adapters/wasmWorkerRunner';
import {
  createWasmWorkerHandler,
  type WasmWorkerBindings,
  type WorkerRequest,
  type WorkerResponse,
} from '@/adapters/workers/wasm.worker';
import ExampleOutputPane from '@/components/ExampleOutputPane.vue';
import PlaygroundPane from '@/components/PlaygroundPane.vue';
import StudioApp from '@/components/StudioApp.vue';
import TestBenchPane from '@/components/TestBenchPane.vue';
import VisCanvas2D from '@/components/vis/VisCanvas2D.vue';
import VisStagePane from '@/components/vis/VisStagePane.vue';
import {
  computeNiceAxisTicks,
  createPlotViewport,
  fitCameraToBBox,
} from '@/components/vis/camera2d';
import { OfflineAlgorithmAdvisor } from '@/core/advisor/archetypes';
import { ReceiverKindSchema, type SuiteTestCaseInput, type VisSceneIR, type VisTrace } from '@/core/domain/schemas';
import { DomPuzzleExtractor, resolveYearAndDay } from '@/core/extractor/domExtractor';
import { DeterministicBriefPurifier } from '@/core/extractor/testExtractor';
import { isAllowedAocTabUrl } from '@/core/messaging/mv3Policy';
import type { IStorageVault, ITranslator, IWasmRunner, SuiteRunHandlers } from '@/core/ports';
import { ChromeBuiltInTranslator } from '@/core/translator/chromeTranslator';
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
import { aoclangLanguage } from '@/editor/aoclangLanguage';
import {
  getMembersForType,
  isSymbolVisibleInScope,
  resolveReceiverType,
} from '@/editor/typeResolver';
// @ts-expect-error ESM script without .d.ts declaration
import { findPathLeaks } from '../../scripts/sync-wasm.mjs';

function tokenizeWithParser(line: string): Array<{ text: string; type: string }> {
  const tree = aoclangLanguage.parser.parse(line);
  const out: Array<{ text: string; type: string }> = [];
  const cursor = tree.cursor();
  do {
    if (cursor.from < cursor.to && !cursor.node.firstChild) {
      out.push({ text: line.slice(cursor.from, cursor.to), type: cursor.name });
    }
  } while (cursor.next());
  return out;
}

function makeStubWasm(
  overrides: Partial<IWasmRunner> = {},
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
    runSuite: vi.fn(async () => ({
      check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
      results: [],
      cancelled: false,
    })),
    kill: vi.fn(),
    dispose: vi.fn(),
    ...overrides,
  };
}

function mountStudio(opts: {
  vault: IStorageVault;
  pageClient: MockAocPageClient;
  wasmRunner?: IWasmRunner;
  translator?: ITranslator;
}) {
  const wasm = opts.wasmRunner ?? makeStubWasm();
  const wrapper = mount(StudioApp, {
    global: {
      provide: {
        [EXTRACTOR_KEY as symbol]: new DomPuzzleExtractor(),
        [PURIFIER_KEY as symbol]: new DeterministicBriefPurifier(),
        [TRANSLATOR_KEY as symbol]: opts.translator ?? new FallbackGlossaryTranslator(),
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

describe('Milestone M6 Regressions', () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it('SPEC §2.2 findPathLeaks detects Unix, Windows, Cargo, and custom checkout/home paths', () => {
    const clean = Buffer.from('\x00asm\x01\x00\x00\x00relative/src/lib.rs', 'utf-8');
    expect(findPathLeaks(clean, '/opt/build/aoc-lang', '/opt/home')).toEqual([]);

    expect(findPathLeaks(Buffer.from('/Users/alice/aoc-lang/src/lib.rs'))).toContain('/Users/');
    expect(findPathLeaks(Buffer.from('/home/ci/work/aoc-lang'))).toContain('/home/');
    expect(findPathLeaks(Buffer.from('C:\\Users\\bob\\aoc-lang\\src'))).toEqual(
      expect.arrayContaining([':\\Users\\']),
    );
    expect(findPathLeaks(Buffer.from('D:\\src\\repo\\aoc-lang\\'))).not.toEqual([]);
    expect(findPathLeaks(Buffer.from('/.cargo/registry/src/index/foo'))).toContain(
      '/.cargo/registry/src/',
    );
    expect(
      findPathLeaks(Buffer.from('/custom/checkout/file.rs'), '/custom/checkout', '/custom/home'),
    ).toContain('/custom/checkout/');
  });

  it('#69: Core profile Part 2 test routes fn main() stdout into rawPart2 and passes', () => {
    const posted: WorkerResponse[] = [];
    const handler = createWasmWorkerHandler((m) => posted.push(m), {
      initSync: vi.fn() as unknown as WasmWorkerBindings['initSync'],
      lint_program: vi.fn(),
      check_program: vi.fn(),
      compile_program: vi.fn() as unknown as WasmWorkerBindings['compile_program'],
      check_project_json: vi.fn(() =>
        JSON.stringify({ ok: true, diagnostics: [], generated_rust: 'fn main() {}' }),
      ),
      run_project_part_json: vi.fn(() =>
        JSON.stringify({
          ok: true,
          diagnostics: [],
          generated_rust: 'fn main() {}',
          setup_ms: 0,
          setup_output: null,
          part1: { output: '42\n', ms: 0.4, interrupted: false },
          part2: null,
          runtime_error: null,
          runtime_error_line: null,
        }),
      ),
    });

    handler({ data: { type: 'INIT', reqId: 1, module: {} as WebAssembly.Module } } as MessageEvent<WorkerRequest>);
    handler({
      data: {
        type: 'RUN_SUITE',
        reqId: 2,
        blockName: 'day01',
        source: 'fn main():\n    print(42)',
        profile: 'core',
        cases: [
          {
            id: 'core-p2',
            label: 'Core Part 2',
            kind: 'example',
            partFilter: 2,
            input: '',
            expectedPart2: '42',
            maxSteps: 1000,
          },
          {
            id: 'core-p1',
            label: 'Core Part 1',
            kind: 'example',
            partFilter: 1,
            input: '',
            expectedPart1: '42',
            maxSteps: 1000,
          },
        ],
      } satisfies WorkerRequest,
    } as MessageEvent<WorkerRequest>);

    const doneMsgs = posted.filter(
      (m): m is Extract<WorkerResponse, { type: 'CASE_DONE' }> => m.type === 'CASE_DONE',
    );
    expect(doneMsgs).toHaveLength(2);
    expect(doneMsgs[0]!.result.status).toBe('pass');
    expect(doneMsgs[0]!.result.part1).toBeNull();
    expect(doneMsgs[0]!.result.part2?.answer).toBe('42');

    expect(doneMsgs[1]!.result.status).toBe('pass');
    expect(doneMsgs[1]!.result.part2).toBeNull();
    expect(doneMsgs[1]!.result.part1?.answer).toBe('42');
  });

  it('#155: kill() during post-trap respawn resolves cancelled:true, hasActiveSuiteRun() blocks lint, dispose() settles pending promises', async () => {
    class RespawnWorker {
      onmessage: ((event: MessageEvent<WorkerResponse>) => void) | null = null;
      onerror: ((event: ErrorEvent) => void) | null = null;
      terminated = false;
      initReqId: number | null = null;

      constructor(private readonly idx: number, private readonly holdRespawnInit: boolean) {}

      postMessage(msg: WorkerRequest): void {
        queueMicrotask(() => {
          if (this.terminated) return;
          if (msg.type === 'INIT') {
            this.initReqId = msg.reqId;
            if (this.idx === 0 || !this.holdRespawnInit) {
              this.onmessage?.({ data: { type: 'INIT_OK', reqId: msg.reqId } } as MessageEvent<WorkerResponse>);
            }
            return;
          }
          if (msg.type === 'RUN_SUITE') {
            this.onmessage?.({
              data: {
                type: 'SUITE_COMPILED',
                reqId: msg.reqId,
                check: { ok: true, diagnostics: [], generated_rust: '' },
              },
            } as unknown as MessageEvent<WorkerResponse>);
            this.onmessage?.({
              data: {
                type: 'WORKER_TRAP',
                reqId: msg.reqId,
                caseId: msg.cases[0]!.id,
                message: 'trap',
                isStackOverflow: true,
              },
            } as MessageEvent<WorkerResponse>);
          }
        });
      }

      terminate(): void {
        this.terminated = true;
      }
    }

    // Part A: kill() during post-trap respawn resolves cancelled: true & hasActiveSuiteRun() is true
    let countA = 0;
    const workersA: RespawnWorker[] = [];
    const runnerA = new WasmWorkerRunner({
      compiledModule: {} as WebAssembly.Module,
      workerFactory: () => {
        const w = new RespawnWorker(countA++, true);
        workersA.push(w);
        return w as unknown as Worker;
      },
    });

    const cases: SuiteTestCaseInput[] = [
      { id: 'c1', label: 'c1', kind: 'example', partFilter: 1, input: '', maxSteps: 100 },
      { id: 'c2', label: 'c2', kind: 'example', partFilter: 1, input: '', maxSteps: 100 },
    ];
    const suitePromiseA = runnerA.runSuite('d1', 'part1:\n    pass', cases);
    await new Promise((r) => setTimeout(r, 20));
    expect(workersA).toHaveLength(2);
    await expect(runnerA.lint('d1', 'part1:\n    pass')).rejects.toThrow(/отложена/);

    runnerA.kill();
    const resA = await suitePromiseA;
    expect(resA.cancelled).toBe(true);
    expect(resA.results).toHaveLength(1);
    runnerA.dispose();

    // Part B: dispose() during post-trap respawn rejects pending suite promise cleanly
    let countB = 0;
    const runnerB = new WasmWorkerRunner({
      compiledModule: {} as WebAssembly.Module,
      workerFactory: () => new RespawnWorker(countB++, true) as unknown as Worker,
    });
    const suitePromiseB = runnerB.runSuite('d1', 'part1:\n    pass', cases);
    await new Promise((r) => setTimeout(r, 20));
    runnerB.dispose();
    await expect(suitePromiseB).rejects.toThrow(/disposed/i);
  });

  it('#156 & #208: timed-out LINT trap respawns poisoned worker; INIT ERROR terminates uninitialized worker; check_json trap skips free()', async () => {
    // #208: compiled.check_json() trap must skip compiled.free()
    const freeSpy = vi.fn();
    const posted: WorkerResponse[] = [];
    const handler = createWasmWorkerHandler((m) => posted.push(m), {
      initSync: vi.fn() as unknown as WasmWorkerBindings['initSync'],
      lint_program: vi.fn(),
      check_program: vi.fn(),
      compile_program: vi.fn(() => ({
        check_json: () => {
          throw new RangeError('Maximum call stack size exceeded');
        },
        run_case: vi.fn(),
        free: freeSpy,
      })) as unknown as WasmWorkerBindings['compile_program'],
    });
    handler({ data: { type: 'INIT', reqId: 1, module: {} as WebAssembly.Module } } as MessageEvent<WorkerRequest>);
    handler({
      data: {
        type: 'RUN_SUITE',
        reqId: 2,
        blockName: 'd1',
        source: 'part1:\n    pass',
        cases: [{ id: 'c1', label: 'c1', kind: 'example', partFilter: 1, input: '', maxSteps: 100 }],
      },
    } as MessageEvent<WorkerRequest>);
    expect(freeSpy).not.toHaveBeenCalled();
    expect(posted.some((m) => m.type === 'WORKER_TRAP')).toBe(true);

    // #156: WORKER_TRAP after LINT timeout respawns fresh worker, and INIT ERROR terminates worker
    class TrapAfterTimeoutWorker {
      onmessage: ((event: MessageEvent<WorkerResponse>) => void) | null = null;
      onerror: ((event: ErrorEvent) => void) | null = null;
      terminated = false;
      lintReqId = -1;

      constructor(private readonly idx: number) {}

      postMessage(msg: WorkerRequest): void {
        queueMicrotask(() => {
          if (this.terminated) return;
          if (msg.type === 'INIT') {
            if (this.idx === 1) {
              this.onmessage?.({
                data: { type: 'ERROR', reqId: msg.reqId, message: 'init boom' },
              } as MessageEvent<WorkerResponse>);
            } else {
              this.onmessage?.({ data: { type: 'INIT_OK', reqId: msg.reqId } } as MessageEvent<WorkerResponse>);
            }
            return;
          }
          if (msg.type === 'LINT') {
            this.lintReqId = msg.reqId;
            if (this.idx > 0) {
              this.onmessage?.({
                data: {
                  type: 'LINT_OK',
                  reqId: msg.reqId,
                  data: { ok: true, block_name: msg.blockName, diagnostics: [], warnings: [], symbols: [] },
                },
              } as unknown as MessageEvent<WorkerResponse>);
            }
          }
        });
      }

      emitLateTrap(): void {
        this.onmessage?.({
          data: {
            type: 'WORKER_TRAP',
            reqId: this.lintReqId,
            message: 'late trap',
            isStackOverflow: false,
          },
        } as MessageEvent<WorkerResponse>);
      }

      terminate(): void {
        this.terminated = true;
      }
    }

    const workers: TrapAfterTimeoutWorker[] = [];
    const runner = new WasmWorkerRunner({
      compiledModule: {} as WebAssembly.Module,
      lintCheckTimeoutMs: 20,
      workerFactory: () => {
        const w = new TrapAfterTimeoutWorker(workers.length);
        workers.push(w);
        return w as unknown as Worker;
      },
    });

    await expect(runner.lint('d1', 'part1:\n    pass')).rejects.toThrow(/Превышено время ожидания/);
    workers[0]!.emitLateTrap();
    await new Promise((r) => setTimeout(r, 20));
    // Worker #0 terminated on late WORKER_TRAP; Worker #1 failed INIT ERROR and was terminated
    expect(workers[0]!.terminated).toBe(true);
    expect(workers[1]!.terminated).toBe(true);

    // Subsequent lint spawns healthy Worker #2 instead of sending LINT to uninitialized Worker #1
    const lintRes = await runner.lint('d1', 'part1:\n    pass');
    expect(lintRes.ok).toBe(true);
    expect(workers).toHaveLength(3);
    expect(workers[2]!.terminated).toBe(false);
    runner.dispose();
  });

  it('#157 & #158: Slice/Array/Bytes parity and closed-by-default isSymbolVisibleInScope', () => {
    expect(ReceiverKindSchema.safeParse('Slice').success).toBe(true);
    expect(ReceiverKindSchema.safeParse('Array').success).toBe(true);

    const sliceMembers = getMembersForType({ kind: 'Slice', elem: { kind: 'Int' } }, 'core');
    const sliceGet = sliceMembers.members.find((m) => m.doc.name === 'get');
    const sliceSplit = sliceMembers.members.find((m) => m.doc.name === 'split_at_checked');
    expect(sliceGet?.returnType).toBe('Int?');
    expect(sliceSplit?.returnType).toBe('([Int], [Int])?');
    expect(sliceMembers.members.map((m) => m.doc.name)).toEqual([
      'len',
      'is_empty',
      'get',
      'split_at_checked',
    ]);

    const arrMembers = getMembersForType({ kind: 'Array', elem: { kind: 'u8' }, len: 4 }, 'core');
    expect(arrMembers.members.find((m) => m.doc.name === 'get')?.returnType).toBe('u8?');

    const src = [
      'fn demo(b: Bytes, s: [int], a: [u16; 3]):',
      '    b0 = b[0]',
      '    bs = b[1:3]',
      '    s0 = s[0]',
      '    ss = s[0:2]',
      '    a0 = a[0]',
      '    arr_s = a[0:2]',
      '    for i, x in b:',
      '        y = x',
      '    for j, z in a:',
      '        w = z',
      '',
    ].join('\n');
    const scope = { section: null, fnName: 'demo' };
    expect(resolveReceiverType(src, src.length, 'b0', [], scope, 'core')).toEqual({ kind: 'u8' });
    expect(resolveReceiverType(src, src.length, 'bs', [], scope, 'core')).toEqual({
      kind: 'Slice',
      elem: { kind: 'u8' },
    });
    expect(resolveReceiverType(src, src.length, 's0', [], scope, 'core')).toEqual({ kind: 'Int' });
    expect(resolveReceiverType(src, src.length, 'ss', [], scope, 'core')).toEqual({
      kind: 'Slice',
      elem: { kind: 'Int' },
    });
    expect(resolveReceiverType(src, src.length, 'a0', [], scope, 'core')).toEqual({ kind: 'u16' });
    expect(resolveReceiverType(src, src.length, 'arr_s', [], scope, 'core')).toEqual({
      kind: 'Slice',
      elem: { kind: 'u16' },
    });
    expect(resolveReceiverType(src, src.length, 'b |> as_bytes[1:2]', [], scope, 'core')).toEqual({
      kind: 'Slice',
      elem: { kind: 'u8' },
    });
    expect(
      resolveReceiverType(src, src.indexOf('y = x') + 5, 'i', [], scope, 'core'),
    ).toEqual({ kind: 'usize' });
    expect(
      resolveReceiverType(src, src.indexOf('y = x') + 5, 'x', [], scope, 'core'),
    ).toEqual({ kind: 'u8' });
    expect(
      resolveReceiverType(src, src.indexOf('w = z') + 5, 'j', [], scope, 'core'),
    ).toEqual({ kind: 'usize' });
    expect(
      resolveReceiverType(src, src.indexOf('w = z') + 5, 'z', [], scope, 'core'),
    ).toEqual({ kind: 'u16' });
    expect(resolveReceiverType(src, src.length, 'b |> it[1:2]', [], scope, 'core')).toEqual({
      kind: 'Slice',
      elem: { kind: 'u8' },
    });

    // #158: unknown scopes (test #0, module #2) must NOT leak into root/part1/common
    expect(
      isSymbolVisibleInScope(
        { name: 'secret', scope: 'test #0', kind: 'var', detail: 'Int', ru_type: 'целое' },
        { section: 'part1', fnName: null },
      ),
    ).toBe(false);
    expect(
      isSymbolVisibleInScope(
        { name: 'priv', scope: 'module #2', kind: 'var', detail: 'Int', ru_type: 'целое' },
        { section: null, fnName: null },
      ),
    ).toBe(false);
  });

  it('#159: removeRecord cleans LEGACY_MAP_KEY and getRecord avoids Object.prototype collisions', async () => {
    const memVault = new InMemoryStorageVault();
    await memVault.set('personalInputByKey', { 'u1:2026:1': 'old-secret', 'u1:2026:2': 'keep' });
    await memVault.setRecord('personalInput', 'u1:2026:1', 'new-secret');
    await memVault.removeRecord('personalInput', 'u1:2026:1');

    expect(await memVault.getRecord('personalInput', 'u1:2026:1')).toBeUndefined();
    expect(await memVault.getRecord('personalInput', 'toString')).toBeUndefined();
    expect(await memVault.getRecord('personalInput', 'u1:2026:2')).toBe('keep');

    const rawChromeStore: Record<string, unknown> = {
      codeByDay: { '2026-01': 'legacy-code' },
      'code:2026-01': 'new-code',
    };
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
      const chromeVault = new ChromeStorageVault();
      expect(await chromeVault.getRecord('code', 'toString')).toBeUndefined();
      await chromeVault.removeRecord('code', '2026-01');
      expect(await chromeVault.getRecord('code', '2026-01')).toBeUndefined();
      expect(rawChromeStore.codeByDay).toBeUndefined();
    } finally {
      (globalThis as Record<string, unknown>).chrome = prevChrome;
    }
  });

  it('#160: strict port check in isAllowedAocTabUrl & navSeq race guard in ChromeAocPageClient', async () => {
    vi.useFakeTimers();
    expect(isAllowedAocTabUrl('https://adventofcode.com/2026/day/1')).toBe(true);
    expect(isAllowedAocTabUrl('https://adventofcode.com:8443/2026/day/1')).toBe(false);
    expect(isAllowedAocTabUrl('https://adventofcode.com.evil.tld/2026/day/1')).toBe(false);

    let navListener!: (url: string) => void;
    let resolveDay1!: (val: unknown) => void;
    let resolveDay2!: (val: unknown) => void;
    let callCount = 0;
    const prevChrome = (globalThis as Record<string, unknown>).chrome;
    const connectSpy = vi.fn(() => ({
      postMessage: vi.fn(),
      disconnect: vi.fn(),
      onMessage: { addListener: vi.fn() },
      onDisconnect: { addListener: vi.fn() },
    }));
    (globalThis as Record<string, unknown>).chrome = {
      devtools: {
        inspectedWindow: { tabId: 42 },
        network: {
          onNavigated: {
            addListener: (fn: (url: string) => void) => {
              navListener = fn;
            },
            removeListener: vi.fn(),
          },
        },
      },
      runtime: {
        id: 'ext-1',
        connect: connectSpy,
        sendMessage: vi.fn(
          () =>
            new Promise((resolve) => {
              callCount += 1;
              if (callCount === 1) resolveDay1 = resolve;
              else resolveDay2 = resolve;
            }),
        ),
      },
    };

    try {
      const client = new ChromeAocPageClient(new InMemoryStorageVault());
      const emitted: number[] = [];
      client.onSnapshotChanged((s) => {
        if (s.day !== null) emitted.push(s.day);
      });

      // Spoofed URL must NOT trigger relay/sync
      navListener('https://adventofcode.com.evil.tld/2026/day/1');
      await vi.advanceTimersByTimeAsync(1000);
      expect(callCount).toBe(0);

      // Navigate Day 1 -> rapidly navigate Day 2 before Day 1 snapshot resolves
      navListener('https://adventofcode.com/2026/day/1');
      await vi.advanceTimersByTimeAsync(500);
      expect(callCount).toBe(1);

      navListener('https://adventofcode.com/2026/day/2');
      await vi.advanceTimersByTimeAsync(500);
      expect(callCount).toBe(2);

      const makeSnap = (day: number) => ({
        ok: true,
        data: {
          url: `https://adventofcode.com/2026/day/${day}`,
          isPuzzlePage: true,
          isCalendarPage: false,
          year: 2026,
          day,
          maxDays: 12,
          isFinalDay: false,
          title: `Day ${day}`,
          userLabel: 'u',
          userHash: 'u1',
          stars: 0,
          solvedAnswers: { part1: null, part2: null },
          activeSubmitLevel: 1,
          hasInputLink: true,
          parts: [],
        },
      });

      resolveDay2(makeSnap(2));
      await Promise.resolve();
      await Promise.resolve();
      resolveDay1(makeSnap(1));
      await Promise.resolve();
      await Promise.resolve();

      expect(emitted).toEqual([2]);
      client.dispose();
    } finally {
      (globalThis as Record<string, unknown>).chrome = prevChrome;
    }
  });

  it('#161: ChromeBuiltInTranslator create timeout stops downloadprogress and destroys late instance', async () => {
    vi.useFakeTimers();
    const destroySpy = vi.fn();
    let emitProgress!: (evt: { loaded: number }) => void;
    let resolveCreate!: (inst: { translate: (s: string) => Promise<string>; destroy: () => void }) => void;
    const prevTranslator = (globalThis as Record<string, unknown>).Translator;
    (globalThis as Record<string, unknown>).Translator = {
      availability: vi.fn(async () => 'downloadable'),
      create: vi.fn(
        (opts: { monitor?: (m: { addEventListener: (t: string, cb: (e: { loaded: number }) => void) => void }) => void }) => {
          opts.monitor?.({
            addEventListener: (_t, cb) => {
              emitProgress = cb;
            },
          });
          return new Promise((resolve) => {
            resolveCreate = resolve;
          });
        },
      ),
    };

    try {
      const tr = new ChromeBuiltInTranslator(new InMemoryStorageVault());
      const progressEvents: number[] = [];
      const readyPromise = tr.ensureReady((p) => {
        if (p.downloadPercent !== null) progressEvents.push(p.downloadPercent);
      });

      await vi.advanceTimersByTimeAsync(1);
      emitProgress({ loaded: 0.25 });
      expect(progressEvents).toEqual([25]);

      await vi.advanceTimersByTimeAsync(10_000);
      const res = await readyPromise;
      expect(res.availability).toBe('fallback');

      // Late downloadprogress must be ignored; late create resolve must call destroy()
      emitProgress({ loaded: 0.9 });
      expect(progressEvents).toEqual([25]);

      resolveCreate({ translate: async (s) => s, destroy: destroySpy });
      await Promise.resolve();
      await Promise.resolve();
      expect(destroySpy).toHaveBeenCalledTimes(1);
    } finally {
      (globalThis as Record<string, unknown>).Translator = prevTranslator;
    }
  });

  it('#162, #169, #212, #215: PlaygroundPane bottom dock tab click, generated.rs re-emit, VFS tab keyboard nav, and diag.file jump', async () => {
    vi.useFakeTimers();
    const visTrace: VisTrace = {
      version: 1,
      title: 'T',
      truncated: false,
      scenes: [
        {
          id: 1,
          name: 'S1',
          section: 'part1',
          kind: 'plane',
          scale: 'auto',
          yAxis: 'up',
          showGrid: true,
          accumulate: true,
          groups: [],
          steps: [{ index: 1, caption: 'step 1', ms: 100 }],
          items: [{ op: 'point', x: 1, y: 2, bornStep: 1, bg: false }],
        } satisfies VisSceneIR,
      ],
    };
    const mockClient = new MockAocPageClient('2026-day3');
    const vault = new InMemoryStorageVault();
    const wasm = makeStubWasm({
      runSuite: vi.fn(async (_b, _s, cases, handlers) => {
        const res = {
          caseId: cases[0]!.id,
          label: cases[0]!.label,
          kind: 'example' as const,
          partFilter: 1 as const,
          status: 'pass' as const,
          setupMs: 0.1,
          setupOutput: null,
          part1: { output: '1\n', answer: '1', expected: '1', matched: true, ms: 0.1, interrupted: false },
          part2: null,
          runtimeError: null,
          runtimeErrorLine: null,
          vis: visTrace,
        };
        handlers?.onCaseDone?.(res);
        return { check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' }, results: [res], cancelled: false };
      }),
    });

    const { wrapper } = mountStudio({ vault, pageClient: mockClient, wasmRunner: wasm });
    await flushPromises();

    await wrapper.get('[data-testid="layout-wide"] [data-testid="run-examples-btn"]').trigger('click');
    await flushPromises();
    await wrapper.get('[data-testid="toggle-bottom-dock"]').trigger('click');
    expect(wrapper.get('[data-testid="bottom-vis-dock"]').classes()).toContain('slot-collapsed');

    // #162: clicking tab on collapsed bottom dock uncollapses without double-toggling back to collapsed
    await wrapper.get('[data-testid="bottom-tab-output"]').trigger('click');
    await flushPromises();
    expect(wrapper.get('[data-testid="bottom-vis-dock"]').classes()).not.toContain('slot-collapsed');
    wrapper.unmount();

    // #169, #212, #215 on PlaygroundPane directly
    const pg = mount(PlaygroundPane, {
      props: {
        code: 'part1:\n    pass',
        generatedRust: '',
        blockName: 'day03',
        dayKey: '2026-03',
        profile: 'aoc',
        projectFiles: { 'a.aoc': 'fn a(): pass', 'b.aoc': 'fn b(): pass' },
        activeFile: null,
        theme: 'dark',
        diagnostics: [{ line: 4, col: 2, file: 'b.aoc', message: 'bad type' }],
        warnings: [],
        symbols: [],
        lintOk: false,
        isRunning: false,
        wasmReady: false,
        inspectedTestCase: {
          id: 'c1',
          part: 1,
          label: 'Ex1',
          input: '',
          expectedAnswer: '',
          confidence: 'high',
          source: 'caption-before-pre',
          contextSnippet: '',
        },
        inspectedResult: null,
      },
    });

    // #169: open generated.rs while wasmReady=false, then flip wasmReady=true and change profile
    await pg.get('[data-testid="tab-rust"]').trigger('click');
    expect(pg.emitted('openGeneratedRust')).toBeUndefined();
    await pg.setProps({ wasmReady: true });
    expect(pg.emitted('openGeneratedRust')).toHaveLength(1);
    await pg.setProps({ profile: 'core' });
    await vi.advanceTimersByTimeAsync(150);
    expect(pg.emitted('openGeneratedRust')).toHaveLength(2);

    // #212: ArrowRight cycles main -> a.aoc -> b.aoc -> rust
    await pg.get('[data-testid="tab-aoc"]').trigger('click');
    await pg.get('[data-testid="tab-aoc"]').trigger('keydown', { key: 'ArrowRight' });
    expect(pg.emitted('update:activeFile')?.at(-1)).toEqual(['a.aoc']);
    await pg.setProps({ activeFile: 'a.aoc' });
    await pg.get('[data-testid="tab-vfs-a.aoc"]').trigger('keydown', { key: 'ArrowRight' });
    expect(pg.emitted('update:activeFile')?.at(-1)).toEqual(['b.aoc']);
    await pg.setProps({ activeFile: 'b.aoc' });
    await pg.get('[data-testid="tab-vfs-b.aoc"]').trigger('keydown', { key: 'ArrowLeft' });
    expect(pg.emitted('update:activeFile')?.at(-1)).toEqual(['a.aoc']);

    // #215: ExampleOutputPane displays diag.file and forwards (line, file) to PlaygroundPane
    const exOut = pg.findComponent(ExampleOutputPane);
    expect(exOut.text()).toContain('b.aoc · Строка 4:2 — bad type');
    await exOut.get('.runtime-err-btn').trigger('click');
    expect(exOut.emitted('jumpToLine')?.[0]).toEqual([4, 'b.aoc']);
    expect(pg.emitted('update:activeFile')?.at(-1)).toEqual(['b.aoc']);
    pg.unmount();
  });

  it('#163 & #214: atomic applySnapshot prevents Day 1 tests from corrupting Day 2 and queues profile in saveDay', async () => {
    const mockClient = new MockAocPageClient('2026-day1');
    const baseVault = new InMemoryStorageVault();
    await baseVault.setRecord('customTests', '2026-01', [
      {
        id: 't1',
        part: 1,
        label: 'Day 1 Test',
        input: '1',
        expectedAnswer: '1',
        confidence: 'custom',
        source: 'custom',
        contextSnippet: '',
        isCustom: true,
      },
    ]);
    await baseVault.setRecord('customTests', '2026-02', [
      {
        id: 't2',
        part: 1,
        label: 'Day 2 Test',
        input: '2',
        expectedAnswer: '2',
        confidence: 'custom',
        source: 'custom',
        contextSnippet: '',
        isCustom: true,
      },
    ]);

    let releaseDay2Custom!: () => void;
    let failProfileSave = true;
    const vault: IStorageVault = {
      get: (k) => baseVault.get(k),
      set: (k, v) => baseVault.set(k, v),
      removeRecord: (ns, id) => baseVault.removeRecord(ns, id),
      listRecordIds: (ns) => baseVault.listRecordIds(ns),
      getRecord: async (ns, id) => {
        if (ns === 'customTests' && id === '2026-02') {
          await new Promise<void>((resolve) => {
            releaseDay2Custom = resolve;
          });
        }
        return baseVault.getRecord(ns, id);
      },
      setRecord: async (ns, id, val) => {
        if (ns === 'profile' && failProfileSave) {
          throw new Error('QUOTA_BYTES');
        }
        return baseVault.setRecord(ns, id, val);
      },
    };

    const wasm = makeStubWasm();
    const { wrapper } = mountStudio({ vault, pageClient: mockClient, wasmRunner: wasm });
    await flushPromises();

    // #214: setProfile failure sets saveError banner and retry saves it cleanly
    await wrapper.get('[data-testid="layout-wide"] [data-testid="profile-select"]').setValue('core');
    await flushPromises();
    expect(wrapper.find('[data-testid="save-error-banner"]').exists()).toBe(true);
    failProfileSave = false;
    await wrapper.get('[data-testid="retry-save-btn"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[data-testid="save-error-banner"]').exists()).toBe(false);
    expect(await baseVault.getRecord('profile', '2026-01')).toBe('core');

    // #163: Switch to Day 2 (stalled on Day 2 customTests read), attempt addCustomTest mid-flight
    mockClient.selectScenario('2026-day2');
    await Promise.resolve();
    await Promise.resolve();
    await wrapper.get('[data-testid="layout-wide"] [data-testid="add-custom-test-btn"]').trigger('click');
    await flushPromises();
    await wrapper.get('[data-testid="layout-wide"] [data-testid="run-examples-btn"]').trigger('click');
    await wrapper.get('[data-testid="layout-wide"] [data-testid="run-personal-btn"]').trigger('click');
    expect(wasm.runSuite).not.toHaveBeenCalled();
    releaseDay2Custom();
    await flushPromises();

    const storedDay2 = await baseVault.getRecord('customTests', '2026-02');
    expect(storedDay2).toHaveLength(1);
    expect(storedDay2?.[0]?.id).toBe('t2');
    wrapper.unmount();
  });

  it('#164, #166, #167, #211: killExecution status+deferredLint, atomic personal snapshot+exportRevision, translateSeq, visMaximized reset', async () => {
    const mockClient = new MockAocPageClient('2026-day3');
    const vault = new InMemoryStorageVault();
    let resolveSuite!: (val: Awaited<ReturnType<IWasmRunner['runSuite']>>) => void;
    let capturedHandlers: SuiteRunHandlers | undefined;
    let resolvePersonal!: (val: string) => void;
    let runCall = 0;

    vi.spyOn(mockClient, 'fetchPersonalInput').mockImplementation(
      () =>
        new Promise((resolve) => {
          resolvePersonal = resolve;
        }),
    );

    const lintSpy = vi.fn(async (blockName: string) => ({
      ok: true,
      block_name: blockName,
      diagnostics: [],
      warnings: [],
      symbols: [],
    }));
    const runSuiteSpy = vi.fn(
      (_b: string, _s: string, cases: SuiteTestCaseInput[], handlers?: SuiteRunHandlers) => {
        runCall += 1;
        capturedHandlers = handlers;
        if (runCall === 1) {
          handlers?.onCaseStart?.(cases[0]!.id);
          return new Promise<Awaited<ReturnType<IWasmRunner['runSuite']>>>((resolve) => {
            resolveSuite = resolve;
          });
        }
        if (runCall === 2) {
          // #166: personal run returns compiled event AFTER exportRevision bumped
          return Promise.resolve({
            check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
            results: [],
            cancelled: false,
          });
        }
        // #211: full suite with no vis scenes
        const r = {
          caseId: cases[0]!.id,
          label: cases[0]!.label,
          kind: 'example' as const,
          partFilter: 1 as const,
          status: 'pass' as const,
          setupMs: 0,
          setupOutput: null,
          part1: { output: '1\n', answer: '1', expected: '1', matched: true, ms: 0.1, interrupted: false },
          part2: null,
          runtimeError: null,
          runtimeErrorLine: null,
          vis: null,
        };
        handlers?.onCaseDone?.(r);
        return Promise.resolve({
          check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
          results: [r],
          cancelled: false,
        });
      },
    );

    let resolveTranslate1!: (text: string) => void;
    let transCount = 0;
    const translator: ITranslator = {
      id: 'race-tr',
      getProgress: async () => ({ availability: 'downloadable', downloadPercent: 0, engineLabel: 'test' }),
      ensureReady: async () => ({ availability: 'ready', downloadPercent: 100, engineLabel: 'test' }),
      translateBlock: async (blk) => {
        const myCall = ++transCount;
        if (myCall === 1) {
          const text = await new Promise<string>((r) => {
            resolveTranslate1 = r;
          });
          return {
            blockId: blk.id,
            originalHtml: blk.html,
            originalText: blk.text,
            translatedHtml: text,
            translatedText: text,
            engine: 'chrome-builtin',
            glossaryHits: [],
          };
        }
        return {
          blockId: blk.id,
          originalHtml: blk.html,
          originalText: blk.text,
          translatedHtml: `NEW:${blk.id}`,
          translatedText: `NEW:${blk.id}`,
          engine: 'chrome-builtin',
          glossaryHits: [],
        };
      },
    };

    const wasm = makeStubWasm({ lint: lintSpy, runSuite: runSuiteSpy });
    const { wrapper } = mountStudio({ vault, pageClient: mockClient, wasmRunner: wasm, translator });
    await flushPromises();

    // #167: activate second translation while first is in-flight -> stale first must NOT overwrite NEW
    const dlBtn = wrapper.findAll('button').find((b) => b.text().includes('Скачать пакет EN'));
    expect(dlBtn).toBeDefined();
    await dlBtn!.trigger('click');
    await flushPromises();
    resolveTranslate1('STALE_FIRST');
    await flushPromises();
    expect(wrapper.get('[data-testid="brief-pane"]').text()).not.toContain('STALE_FIRST');
    expect(wrapper.get('[data-testid="brief-pane"]').text()).toContain('NEW:');

    // #164: run single case -> schedule deferred lint via code edit -> killExecution()
    const firstCaseCard = wrapper.find('[data-testid^="run-case-"]');
    const caseTestId = firstCaseCard.attributes('data-testid')!;
    const caseId = caseTestId.replace('run-case-', '');
    await firstCaseCard.trigger('click');
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="profile-select"]')
      .setValue('core');
    const lintCallsBeforeKill = lintSpy.mock.calls.length;
    await wrapper.get('[data-testid="layout-wide"] [data-testid="kill-run-btn"]').trigger('click');
    await flushPromises();
    resolveSuite({ check: { ok: true, diagnostics: [], generated_rust: '' }, results: [], cancelled: true });
    await flushPromises();

    expect(wrapper.get(`[data-testid="test-status-${caseId}"]`).text()).toBe('ОСТАНОВЛЕН');
    expect(lintSpy.mock.calls.length).toBeGreaterThan(lintCallsBeforeKill);

    // #166: start personal run, edit code & profile while personalInput fetches -> must pass NEW code & profile, and stale onCompiled ignored
    await wrapper.get('[data-testid="layout-wide"] [data-testid="run-personal-btn"]').trigger('click');
    await wrapper
      .get('[data-testid="layout-wide"] [data-testid="insert-template-tpl-sparse-vec2d"]')
      .trigger('click');
    await wrapper.get('[data-testid="layout-wide"] [data-testid="profile-select"]').setValue('aoc');
    resolvePersonal('1\n2\n');
    await flushPromises();
    expect(runSuiteSpy.mock.calls[1]?.[1]).toContain('is_square');
    expect(runSuiteSpy.mock.calls[1]?.[3]?.profile).toBeUndefined();

    // Simulate stale onCompiled firing after another edit
    await wrapper.get('[data-testid="layout-wide"] [data-testid="profile-select"]').setValue('core');
    capturedHandlers?.onCompiled?.({
      ok: true,
      diagnostics: [],
      generated_rust: '// STALE_RUST',
    });
    await flushPromises();
    await wrapper.get('[data-testid="tab-rust"]').trigger('click');
    expect(wrapper.get('[data-testid="playground-pane"]').text()).not.toContain('STALE_RUST');

    capturedHandlers?.onCaseDone?.({
      caseId: 'personal-input', label: 'old', kind: 'personal', partFilter: 0,
      status: 'pass', setupMs: 0, setupOutput: null,
      part1: { output: '8675309', answer: '8675309', ms: 0, interrupted: false },
      part2: null, runtimeError: null, runtimeErrorLine: null,
    });
    await flushPromises();
    expect(wrapper.text()).not.toContain('8675309');

    // #211: full suite without vis clears visMaximized/activeBottomTab when vis disappears
    await wrapper.get('[data-testid="layout-wide"] [data-testid="run-examples-btn"]').trigger('click');
    await flushPromises();
    expect(wrapper.find('[data-testid="bottom-vis-dock"]').exists()).toBe(false);
    wrapper.unmount();
  });

  it('#165, #210, #213: camera2d MIN_SCALE=1e-18 & aligned ticks, VisCanvas2D cancelCameraAnimation on resize, VisStagePane Space on buttons', async () => {
    // #165
    const vp = createPlotViewport(800, 600);
    const cam = fitCameraToBBox(
      { minX: 0, minY: 0, maxX: 1e12, maxY: 1e12 },
      vp,
      { scaleMode: '1:1', yAxis: 'up' },
    );
    expect(cam.scaleX).toBeLessThan(1e-8);
    expect(cam.scaleX).toBeGreaterThan(1e-18);

    const ticks = computeNiceAxisTicks(0, 1e12, cam.scaleX);
    expect(ticks.gridValues.length).toBeLessThanOrEqual(40);
    expect(ticks.labelValues.size).toBeGreaterThan(0);

    const forcedTicks = computeNiceAxisTicks(1, 1001, 0.5, { forcedGridStep: 1 });
    expect(forcedTicks.gridValues.length).toBeLessThanOrEqual(200);
    expect(forcedTicks.labelValues.size).toBeGreaterThan(0);

    // #210: VisCanvas2D cancels camera animation on resize
    const cancelSpy = vi.spyOn(window, 'cancelAnimationFrame');
    let rafId = 10;
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(() => ++rafId);
    vi.spyOn(window, 'matchMedia').mockImplementation(
      () =>
        ({
          matches: false,
          addEventListener: vi.fn(),
          removeEventListener: vi.fn(),
        }) as unknown as MediaQueryList,
    );
    let roCallback!: ResizeObserverCallback;
    const prevRo = globalThis.ResizeObserver;
    globalThis.ResizeObserver = class {
      constructor(cb: ResizeObserverCallback) {
        roCallback = cb;
      }
      observe() {}
      disconnect() {}
      unobserve() {}
    } as unknown as typeof ResizeObserver;

    try {
      const scene: VisSceneIR = {
        id: 1,
        name: 'S',
        section: 'part1',
        kind: 'plane',
        scale: 'auto',
        yAxis: 'up',
        showGrid: true,
        accumulate: true,
        groups: [],
        steps: [
          { index: 1, caption: 's1', ms: 100 },
          { index: 2, caption: 's2', ms: 100 },
        ],
        items: [
          { op: 'point', x: 0, y: 0, bornStep: 1, bg: false },
          { op: 'point', x: 100, y: 100, bornStep: 2, bg: false },
        ],
      };
      const visCanvas = mount(VisCanvas2D, {
        props: { scene, currentStep: 1, hiddenGroups: new Set<string>(), theme: 'dark' },
      });
      await flushPromises();
      await visCanvas.setProps({ currentStep: 2 });
      const host = visCanvas.get('[data-testid="vis-canvas-2d"]').element as HTMLElement;
      vi.spyOn(host, 'getBoundingClientRect').mockReturnValue({
        width: 640,
        height: 480,
        top: 0,
        left: 0,
        right: 640,
        bottom: 480,
        x: 0,
        y: 0,
        toJSON: () => ({}),
      });
      const before = cancelSpy.mock.calls.length;
      roCallback([], {} as ResizeObserver);
      expect(cancelSpy.mock.calls.length).toBeGreaterThan(before);
      visCanvas.unmount();
    } finally {
      globalThis.ResizeObserver = prevRo;
    }

    // #213: Space on focused button in VisStagePane must not preventDefault or togglePlay
    const trace: VisTrace = {
      version: 1,
      title: 'T',
      truncated: false,
      scenes: [
        {
          id: 1,
          name: 'S',
          section: 'part1',
          kind: 'plane',
          scale: 'auto',
          yAxis: 'up',
          showGrid: true,
          accumulate: true,
          groups: [],
          steps: [
            { index: 1, caption: 's1', ms: 100 },
            { index: 2, caption: 's2', ms: 100 },
          ],
          items: [],
        } satisfies VisSceneIR,
      ],
    };
    const stage = mount(VisStagePane, { props: { trace, theme: 'dark' } });
    const playBtn = stage.get('[data-testid="vis-play-btn"]');
    const spaceEvt = new KeyboardEvent('keydown', { key: ' ', cancelable: true, bubbles: true });
    playBtn.element.dispatchEvent(spaceEvt);
    expect(spaceEvt.defaultPrevented).toBe(false);
    expect(playBtn.classes()).not.toContain('playing');
    stage.unmount();
  });

  it('#168: ExampleOutputPane & TestBenchPane use copyTextToClipboard and only mark copied on ok', async () => {
    const prevClip = navigator.clipboard;
    const prevExec = document.execCommand;
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText: vi.fn(async () => Promise.reject(new Error('Permissions-Policy'))) },
    });
    document.execCommand = vi.fn(() => false);

    try {
      const exPane = mount(ExampleOutputPane, {
        props: {
          testCase: {
            id: 'c1',
            part: 1,
            label: 'Ex1',
            input: '1',
            expectedAnswer: '42',
            confidence: 'high',
            source: 'caption-before-pre',
            contextSnippet: '',
          },
          result: {
            caseId: 'c1',
            label: 'Ex1',
            kind: 'example',
            partFilter: 1,
            status: 'pass',
            setupMs: 0,
            setupOutput: null,
            part1: { output: '42\n', answer: '42', expected: '42', matched: true, ms: 0.1, interrupted: false },
            part2: null,
            runtimeError: null,
            runtimeErrorLine: null,
          },
          isRunning: false,
          isCaseRunning: false,
          wasmReady: true,
          diagnostics: [],
        },
      });
      await exPane.get('[data-testid="copy-example-output-btn"]').trigger('click');
      await flushPromises();
      expect(exPane.get('[data-testid="copy-example-output-btn"]').text()).toBe('Копировать');

      // When execCommand fallback succeeds, copied becomes true
      document.execCommand = vi.fn(() => true);
      await exPane.get('[data-testid="copy-example-output-btn"]').trigger('click');
      await flushPromises();
      expect(exPane.get('[data-testid="copy-example-output-btn"]').text()).toBe('Скопировано');
      exPane.unmount();

      // TestBenchPane also invokes execCommand fallback cleanly
      const tbPane = mount(TestBenchPane, {
        props: {
          snapshot: null,
          testCases: [],
          runResults: {},
          personalResult: {
            caseId: 'personal-input',
            label: 'personal',
            kind: 'personal',
            partFilter: 0,
            status: 'done',
            setupMs: 0,
            setupOutput: null,
            part1: { output: '99\n', answer: '99', ms: 0.1, interrupted: false },
            part2: null,
            runtimeError: null,
            runtimeErrorLine: null,
          },
          personalInputLoading: false,
          personalInputError: null,
          activeRunningCaseId: null,
          testSummary: { total: 0, passed: 0, failed: 0 },
          submittedAnswers: { part1: [], part2: [] },
          submittingPart: null,
          lastSubmitNotice: null,
        },
      });
      await tbPane.get('[data-testid="copy-answer-p1"]').trigger('click');
      await flushPromises();
      expect(document.execCommand).toHaveBeenCalledWith('copy');
      tbPane.unmount();
    } finally {
      Object.defineProperty(navigator, 'clipboard', { configurable: true, value: prevClip });
      document.execCommand = prevExec;
    }
  });

  it('#176 & #220: aoclangLanguage handles != without swallowing ! and highlights # directives with spaces', () => {
    expect(tokenizeWithParser('x!=0')).toEqual([
      { text: 'x', type: 'variableName' },
      { text: '!=', type: 'operator' },
      { text: '0', type: 'number' },
    ]);
    expect(tokenizeWithParser('it!=0')).toEqual([
      { text: 'it', type: 'keyword' },
      { text: '!=', type: 'operator' },
      { text: '0', type: 'number' },
    ]);
    expect(tokenizeWithParser('true!=false')).toEqual([
      { text: 'true', type: 'atom' },
      { text: '!=', type: 'operator' },
      { text: 'false', type: 'atom' },
    ]);
    expect(tokenizeWithParser('sort!(xs)')).toEqual([
      { text: 'sort!', type: 'variableName.function' },
      { text: '(', type: 'punctuation' },
      { text: 'xs', type: 'variableName' },
      { text: ')', type: 'punctuation' },
    ]);

    expect(tokenizeWithParser('#DEFINE N 1')[0]).toEqual({ text: '#DEFINE', type: 'meta' });
    expect(tokenizeWithParser('  # ifdef FOO').find((t) => t.type === 'meta')?.text).toBe('# ifdef');
  });

  it('#209: resolveYearAndDay validates 2015..2100 and 1..getMaxDaysForYear(year)', () => {
    const doc = new DOMParser().parseFromString('<html><body></body></html>', 'text/html');
    expect(resolveYearAndDay(doc, 'https://adventofcode.com/1999/day/99')).toEqual({
      year: null,
      day: null,
    });
    expect(resolveYearAndDay(doc, 'https://adventofcode.com/2025/day/13')).toEqual({
      year: 2025,
      day: null,
    });
    expect(resolveYearAndDay(doc, 'https://adventofcode.com/2025/day/12')).toEqual({
      year: 2025,
      day: 12,
    });
    expect(resolveYearAndDay(doc, 'https://adventofcode.com/2024/day/25')).toEqual({
      year: 2024,
      day: 25,
    });
    expect(resolveYearAndDay(doc, 'https://adventofcode.com/2024/day/26')).toEqual({
      year: 2024,
      day: null,
    });

    const badHeaderDoc = new DOMParser().parseFromString(
      '<header><h1 class="title-event"><a>1999</a></h1></header>',
      'text/html',
    );
    expect(resolveYearAndDay(badHeaderDoc, 'https://adventofcode.com/')).toEqual({
      year: null,
      day: null,
    });
  });
});
