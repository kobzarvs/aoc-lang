import { describe, expect, it, vi } from 'vitest';
import { ChromeAocPageClient } from '@/adapters/chromeAocPageClient';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import { WasmWorkerRunner } from '@/adapters/wasmWorkerRunner';
import {
  classifyTrap,
  createWasmWorkerHandler,
  type WasmWorkerBindings,
  type WorkerRequest,
  type WorkerResponse,
} from '@/adapters/workers/wasm.worker';
import {
  PageMessageSchema,
  RawPuzzleSnapshotSchema,
  type SuiteTestCaseInput,
} from '@/core/domain/schemas';
import {
  isAllowedAocTabUrl,
  isMissingReceiverError,
  isTrustedExtensionSender,
  sendToAocTabWithPolicy,
  verifyPageMatchesPuzzle,
  type TabMessagingAdapter,
} from '@/core/messaging/mv3Policy';

describe('А10 & NEW-D2: Safe MV3 Messaging Policy, Bounds Validation & Wrong-Day Guard', () => {
  it('strictly classifies missing-receiver errors and validates senders, URLs, and year/day bounds', () => {
    expect(
      isMissingReceiverError(new Error('Could not establish connection. Receiving end does not exist.')),
    ).toBe(true);
    expect(isMissingReceiverError(new Error('Receiving end does not exist'))).toBe(true);
    expect(isMissingReceiverError(new Error('The message port closed before a response was received.'))).toBe(
      false,
    );
    expect(isMissingReceiverError(new Error('Network timeout'))).toBe(false);

    expect(isTrustedExtensionSender('ext-123', 'ext-123')).toBe(true);
    expect(isTrustedExtensionSender('evil-ext', 'ext-123')).toBe(false);
    expect(isTrustedExtensionSender(undefined, 'ext-123')).toBe(false);

    expect(isAllowedAocTabUrl('https://adventofcode.com/2026/day/3')).toBe(true);
    expect(isAllowedAocTabUrl('http://adventofcode.com/2026/day/3')).toBe(false);
    expect(isAllowedAocTabUrl('https://evil.example/adventofcode.com')).toBe(false);

    // Schema requires year & day on AOC_FILL_ANSWER / AOC_SUBMIT_ANSWER and enforces 12-day era bounds
    expect(
      PageMessageSchema.safeParse({ type: 'AOC_SUBMIT_ANSWER', part: 1, value: '42' }).success,
    ).toBe(false);
    expect(
      PageMessageSchema.safeParse({
        type: 'AOC_SUBMIT_ANSWER',
        year: 2026,
        day: 13,
        part: 1,
        value: '42',
      }).success,
    ).toBe(false);
    expect(
      PageMessageSchema.safeParse({
        type: 'AOC_SUBMIT_ANSWER',
        year: 2026,
        day: 12,
        part: 1,
        value: '42',
      }).success,
    ).toBe(true);
    expect(
      PageMessageSchema.safeParse({
        type: 'AOC_FETCH_INPUT',
        year: 2024,
        day: 25,
      }).success,
    ).toBe(true);
    expect(
      PageMessageSchema.safeParse({
        type: 'AOC_FETCH_INPUT',
        year: 2014,
        day: 1,
      }).success,
    ).toBe(false);
  });

  it('handshakes via AOC_PING before AOC_SUBMIT_ANSWER and NEVER retries AOC_SUBMIT_ANSWER on transport error', async () => {
    const sent: unknown[] = [];
    let injected = 0;

    const adapter: TabMessagingAdapter = {
      injectContentScript: vi.fn(async () => {
        injected += 1;
      }),
      sendMessage: vi.fn(async (_tabId, payload) => {
        sent.push(payload);
        const type = (payload as { type: string }).type;
        if (type === 'AOC_PING') {
          if (injected === 0) {
            throw new Error('Could not establish connection. Receiving end does not exist.');
          }
          return { ok: true };
        }
        if (type === 'AOC_SUBMIT_ANSWER') {
          // Simulate channel dropping AFTER content script received submit
          throw new Error('The message port closed before a response was received.');
        }
        return { ok: true };
      }),
    };

    await expect(
      sendToAocTabWithPolicy(adapter, 7, {
        type: 'AOC_SUBMIT_ANSWER',
        year: 2026,
        day: 3,
        part: 1,
        value: '1234',
      }),
    ).rejects.toThrow(/повторная отправка заблокирована/i);

    // Ping failed -> injected once -> Ping succeeded -> AOC_SUBMIT_ANSWER dispatched EXACTLY ONCE!
    expect(injected).toBe(1);
    const submitCalls = sent.filter((p) => (p as { type: string }).type === 'AOC_SUBMIT_ANSWER');
    expect(submitCalls).toHaveLength(1);
  });

  it('retries idempotent commands ONLY on missing-receiver error and never injects on other errors', async () => {
    let attempts = 0;
    const injectSpy = vi.fn(async () => undefined);
    const adapter: TabMessagingAdapter = {
      injectContentScript: injectSpy,
      sendMessage: vi.fn(async () => {
        attempts += 1;
        if (attempts === 1) {
          throw new Error('Receiving end does not exist');
        }
        return { ok: true, data: { url: 'https://adventofcode.com/2026/day/3' } };
      }),
    };

    const ok = await sendToAocTabWithPolicy(adapter, 1, { type: 'AOC_GET_SNAPSHOT' });
    expect(ok).toEqual({ ok: true, data: { url: 'https://adventofcode.com/2026/day/3' } });
    expect(injectSpy).toHaveBeenCalledTimes(1);

    // Non-missing-receiver error must NOT trigger executeScript injection
    const injectSpy2 = vi.fn(async () => undefined);
    const adapter2: TabMessagingAdapter = {
      injectContentScript: injectSpy2,
      sendMessage: vi.fn(async () => {
        throw new Error('Extension context invalidated');
      }),
    };
    await expect(
      sendToAocTabWithPolicy(adapter2, 1, { type: 'AOC_GET_SNAPSHOT' }),
    ).rejects.toThrow('Extension context invalidated');
    expect(injectSpy2).not.toHaveBeenCalled();
  });

  it('rejects wrong-day answer fill and submit (NEW-D2)', async () => {
    expect(verifyPageMatchesPuzzle(2026, 4, 2026, 3)).toEqual({
      ok: false,
      reason: expect.stringContaining('2026/day/4'),
    });
    expect(verifyPageMatchesPuzzle(2026, 3, 2026, 3)).toEqual({ ok: true });

    const client = new MockAocPageClient('2026-day3');
    const wrongFill = await client.fillAnswerInput(2026, 4, 1, '999');
    expect(wrongFill.ok).toBe(false);
    expect(client.lastFilledAnswer).toBeNull();

    const wrongSubmit = await client.submitAnswer(2026, 4, 1, '999');
    expect(wrongSubmit.ok).toBe(false);
    expect(client.lastSubmittedAnswer).toBeNull();
  });

  it('cleans up ChromeAocPageClient onNavigated listener and port on dispose()', () => {
    const addNavListener = vi.fn();
    const removeNavListener = vi.fn();
    const disconnect = vi.fn();
    const prevChrome = (globalThis as Record<string, unknown>).chrome;
    (globalThis as Record<string, unknown>).chrome = {
      devtools: {
        inspectedWindow: { tabId: 9 },
        network: {
          onNavigated: {
            addListener: addNavListener,
            removeListener: removeNavListener,
          },
        },
      },
      runtime: {
        id: 'ext-1',
        connect: vi.fn(() => ({
          postMessage: vi.fn(),
          disconnect,
          onMessage: { addListener: vi.fn() },
          onDisconnect: { addListener: vi.fn() },
        })),
      },
    };

    try {
      const client = new ChromeAocPageClient(new InMemoryStorageVault());
      expect(addNavListener).toHaveBeenCalledTimes(1);
      client.dispose();
      expect(removeNavListener).toHaveBeenCalledTimes(1);
      expect(removeNavListener).toHaveBeenCalledWith(addNavListener.mock.calls[0]![0]);
      expect(disconnect).toHaveBeenCalledTimes(1);
    } finally {
      (globalThis as Record<string, unknown>).chrome = prevChrome;
    }
  });
});

describe('WasmWorkerRunner: Fresh Worker Respawn on Trap, Continuation & Timeouts', () => {
  class FakeWorker {
    onmessage: ((event: MessageEvent<WorkerResponse>) => void) | null = null;
    onerror: ((event: ErrorEvent) => void) | null = null;
    terminated = false;
    posted: WorkerRequest[] = [];

    constructor(private readonly handler: (req: WorkerRequest, w: FakeWorker) => void) {}

    postMessage(msg: WorkerRequest): void {
      this.posted.push(msg);
      queueMicrotask(() => {
        if (!this.terminated) {
          this.handler(msg, this);
        }
      });
    }

    emit(msg: WorkerResponse): void {
      this.onmessage?.({ data: msg } as MessageEvent<WorkerResponse>);
    }

    terminate(): void {
      this.terminated = true;
    }
  }

  it('terminates poisoned worker on WORKER_TRAP, respawns fresh worker, and continues remaining cases', async () => {
    const workers: FakeWorker[] = [];
    const fakeModule = {} as WebAssembly.Module;

    const runner = new WasmWorkerRunner({
      compiledModule: fakeModule,
      workerFactory: () => {
        const idx = workers.length;
        const w = new FakeWorker((req, self) => {
          if (req.type === 'INIT') {
            self.emit({ type: 'INIT_OK', reqId: req.reqId });
            return;
          }
          if (req.type === 'RUN_SUITE') {
            if (!req.skipCompiledEvent) {
              self.emit({
                type: 'SUITE_COMPILED',
                reqId: req.reqId,
                check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
              });
            }
            for (const tc of req.cases) {
              self.emit({ type: 'CASE_START', reqId: req.reqId, caseId: tc.id });
              if (idx === 0 && tc.id === 'case-1') {
                // Worker #0 traps with stack overflow on case-1
                self.emit({
                  type: 'WORKER_TRAP',
                  reqId: req.reqId,
                  caseId: tc.id,
                  message: 'Maximum call stack size exceeded',
                  isStackOverflow: true,
                });
                return;
              }
              self.emit({
                type: 'CASE_DONE',
                reqId: req.reqId,
                result: {
                  caseId: tc.id,
                  label: tc.label,
                  kind: tc.kind,
                  partFilter: tc.partFilter,
                  status: 'pass',
                  setupMs: 0.1,
                  setupOutput: null,
                  part1: { output: '42\n', answer: '42', expected: '42', matched: true, ms: 0.1, interrupted: false },
                  part2: null,
                  runtimeError: null,
                  runtimeErrorLine: null,
                },
              });
            }
            self.emit({ type: 'SUITE_DONE', reqId: req.reqId });
          }
        });
        workers.push(w);
        return w as unknown as Worker;
      },
    });

    const cases: SuiteTestCaseInput[] = [
      { id: 'case-1', label: 'Trap case', kind: 'example', partFilter: 1, input: 'bad', expectedPart1: '1', maxSteps: 1000 },
      { id: 'case-2', label: 'Healthy case', kind: 'example', partFilter: 1, input: 'ok', expectedPart1: '42', maxSteps: 1000 },
    ];

    const compiledEvents: number[] = [];
    const doneIds: string[] = [];
    const res = await runner.runSuite('day01', 'part1:\n    print(42)', cases, {
      onCompiled: () => compiledEvents.push(1),
      onCaseDone: (r) => doneIds.push(r.caseId),
    });

    expect(workers).toHaveLength(2);
    expect(workers[0]!.terminated).toBe(true);
    expect(workers[1]!.terminated).toBe(false);
    expect(compiledEvents).toHaveLength(1);
    expect(doneIds).toEqual(['case-1', 'case-2']);
    expect(res.cancelled).toBe(false);
    expect(res.results).toHaveLength(2);
    expect(res.results[0]!.status).toBe('error');
    expect(res.results[0]!.runtimeError).toContain('Переполнение стека');
    expect(res.results[1]!.status).toBe('pass');
    expect(res.results[1]!.part1?.answer).toBe('42');

    runner.dispose();
  });

  it('rejects timed-out lint requests and swallows eager respawn failure on kill()', async () => {
    let workerCount = 0;
    const runner = new WasmWorkerRunner({
      compiledModule: {} as WebAssembly.Module,
      lintCheckTimeoutMs: 40,
      initTimeoutMs: 40,
      workerFactory: () => {
        workerCount += 1;
        const w = new FakeWorker((req, self) => {
          if (req.type === 'INIT' && workerCount === 1) {
            self.emit({ type: 'INIT_OK', reqId: req.reqId });
          }
          // Intentionally never reply to LINT or subsequent INIT (simulates hang / failed respawn)
        });
        return w as unknown as Worker;
      },
    });

    await expect(runner.lint('day01', 'part1:\n    pass')).rejects.toThrow(/Превышено время ожидания/);
    // kill() triggers eager respawn which times out -> must NOT cause unhandledRejection
    runner.kill();
    await new Promise((r) => setTimeout(r, 80));
    runner.dispose();
  });

  it('Н-01 & Н-26: LINT/CHECK timeout never terminates active RUN_SUITE and personal timeout override works', async () => {
    vi.useFakeTimers();
    try {
      const workers: FakeWorker[] = [];
      let suiteReqId = -1;
      const runner = new WasmWorkerRunner({
        compiledModule: {} as WebAssembly.Module,
        lintCheckTimeoutMs: 5_000,
        caseTimeoutMs: 30_000,
        workerFactory: () => {
          const w = new FakeWorker((req, self) => {
            if (req.type === 'INIT') {
              self.emit({ type: 'INIT_OK', reqId: req.reqId });
              return;
            }
            if (req.type === 'RUN_SUITE') {
              suiteReqId = req.reqId;
              self.emit({
                type: 'SUITE_COMPILED',
                reqId: req.reqId,
                check: { ok: true, diagnostics: [], generated_rust: 'fn main() {}' },
              });
              self.emit({ type: 'CASE_START', reqId: req.reqId, caseId: 'personal-input' });
            }
            // Intentionally hold RUN_SUITE and never reply to CHECK
          });
          workers.push(w);
          return w as unknown as Worker;
        },
      });

      const cases: SuiteTestCaseInput[] = [
        {
          id: 'personal-input',
          label: 'Мой input.txt',
          kind: 'personal',
          partFilter: 0,
          input: '1\n2',
          maxSteps: 1_000_000_000,
        },
      ];

      let suiteSettled = false;
      const suitePromise = runner
        .runSuite('day01', 'part1:\n    print(42)', cases, { caseTimeoutMs: 180_000 })
        .then((res) => {
          suiteSettled = true;
          return res;
        });

      await vi.advanceTimersByTimeAsync(10);
      expect(workers).toHaveLength(1);
      expect(suiteReqId).toBeGreaterThan(0);

      // Live lint during active RUN_SUITE is rejected immediately without touching worker
      await expect(runner.lint('day01', 'part1:\n    print(1)')).rejects.toThrow(/отложена/);
      expect(workers[0]!.terminated).toBe(false);

      // Manual check() times out at 5s -> ONLY check rejects; worker stays alive and RUN_SUITE keeps running
      const checkPromise = runner.check('day01', 'part1:\n    print(1)');
      const checkRejection = expect(checkPromise).rejects.toThrow(/Превышено время ожидания/);
      await vi.advanceTimersByTimeAsync(5_100);
      await checkRejection;
      expect(workers[0]!.terminated).toBe(false);
      expect(suiteSettled).toBe(false);

      // Н-26: advancing past 30s (default example timeout) must NOT abort 180s personal run
      await vi.advanceTimersByTimeAsync(35_000);
      expect(workers[0]!.terminated).toBe(false);
      expect(suiteSettled).toBe(false);

      // Finish RUN_SUITE cleanly
      workers[0]!.emit({
        type: 'CASE_DONE',
        reqId: suiteReqId,
        result: {
          caseId: 'personal-input',
          label: 'Мой input.txt',
          kind: 'personal',
          partFilter: 0,
          status: 'pass',
          setupMs: 1,
          setupOutput: null,
          part1: {
            output: '42\n',
            answer: '42',
            ms: 10,
            interrupted: false,
          },
          part2: null,
          runtimeError: null,
          runtimeErrorLine: null,
        },
      });
      workers[0]!.emit({ type: 'SUITE_DONE', reqId: suiteReqId });

      const finalRes = await suitePromise;
      expect(finalRes.cancelled).toBe(false);
      expect(finalRes.results[0]?.part1?.answer).toBe('42');
      runner.dispose();
    } finally {
      vi.useRealTimers();
    }
  });

  it('Н-27: RawPuzzleSnapshotSchema rejects malformed snapshots in ChromeAocPageClient', async () => {
    expect(RawPuzzleSnapshotSchema.safeParse({ url: 'https://adventofcode.com/2026/day/1' }).success).toBe(
      false,
    );

    const prevChrome = (globalThis as Record<string, unknown>).chrome;
    const portCallbacks: Array<(msg: unknown) => void> = [];
    (globalThis as Record<string, unknown>).chrome = {
      devtools: {
        inspectedWindow: { tabId: 42 },
        network: {
          onNavigated: { addListener: vi.fn(), removeListener: vi.fn() },
        },
      },
      runtime: {
        id: 'ext-snap',
        connect: vi.fn(() => ({
          postMessage: vi.fn(),
          disconnect: vi.fn(),
          onMessage: {
            addListener: (cb: (msg: unknown) => void) => {
              portCallbacks.push(cb);
            },
          },
          onDisconnect: { addListener: vi.fn() },
        })),
        sendMessage: vi.fn(async () => ({
          ok: true,
          data: { broken: true },
        })),
      },
    };

    try {
      const client = new ChromeAocPageClient(new InMemoryStorageVault());
      const listener = vi.fn();
      client.onSnapshotChanged(listener);

      // Malformed push over port is silently ignored
      for (const cb of portCallbacks) {
        cb({ type: 'AOC_SNAPSHOT_UPDATED', snapshot: { url: 123 } });
      }
      expect(listener).not.toHaveBeenCalled();

      // Malformed response to getSnapshot throws a clear Russian error
      await expect(client.getSnapshot()).rejects.toThrow(/повреждённый снимок/i);
      client.dispose();
    } finally {
      (globalThis as Record<string, unknown>).chrome = prevChrome;
    }
  });

  it('Б14: cold first-run deep recursion trap skips free(), poisons worker, and recovers on respawn', async () => {
    expect(classifyTrap(new RangeError('Maximum call stack size exceeded')).isStackOverflow).toBe(
      true,
    );
    const firefoxErr = new Error('too much recursion');
    firefoxErr.name = 'InternalError';
    expect(classifyTrap(firefoxErr).isStackOverflow).toBe(true);

    const freeCalls: number[] = [];
    let workerSeq = 0;

    class RealHandlerWorker {
      onmessage: ((event: MessageEvent<WorkerResponse>) => void) | null = null;
      onerror: ((event: ErrorEvent) => void) | null = null;
      terminated = false;
      private readonly handler: (event: MessageEvent<WorkerRequest>) => void;

      constructor(workerIdx: number) {
        this.handler = createWasmWorkerHandler(
          (msg) => {
            if (!this.terminated) {
              this.onmessage?.({ data: msg } as MessageEvent<WorkerResponse>);
            }
          },
          {
            initSync: vi.fn() as unknown as WasmWorkerBindings['initSync'],
            lint_program: vi.fn(() => JSON.stringify({ ok: true, diagnostics: [], warnings: [], symbols: [] })),
            check_program: vi.fn(() => JSON.stringify({ ok: true, diagnostics: [], generated_rust: 'fn main() {}' })),
            compile_program: vi.fn(() => ({
              check_json: () => JSON.stringify({ ok: true, diagnostics: [], generated_rust: 'fn main() {}' }),
              run_case: (input: string) => {
                if (workerIdx === 0 && input === 'down(500)') {
                  throw new RangeError('Maximum call stack size exceeded');
                }
                return JSON.stringify({
                  ok: true,
                  diagnostics: [],
                  generated_rust: 'fn main() {}',
                  setup_ms: 0.1,
                  setup_output: null,
                  part1: { output: '42\n', ms: 0.2, interrupted: false },
                  part2: null,
                  runtime_error: null,
                  runtime_error_line: null,
                });
              },
              free: () => {
                freeCalls.push(workerIdx);
              },
            })) as unknown as WasmWorkerBindings['compile_program'],
          },
        );
      }

      postMessage(msg: WorkerRequest): void {
        queueMicrotask(() => {
          if (!this.terminated) {
            this.handler({ data: msg } as MessageEvent<WorkerRequest>);
          }
        });
      }

      terminate(): void {
        this.terminated = true;
      }
    }

    const workers: RealHandlerWorker[] = [];
    const runner = new WasmWorkerRunner({
      compiledModule: {} as WebAssembly.Module,
      workerFactory: () => {
        const w = new RealHandlerWorker(workerSeq++);
        workers.push(w);
        return w as unknown as Worker;
      },
    });

    const cases: SuiteTestCaseInput[] = [
      {
        id: 'cold-deep-500',
        label: 'down(500)',
        kind: 'example',
        partFilter: 1,
        input: 'down(500)',
        expectedPart1: '0',
        maxSteps: 5_000_000,
      },
      {
        id: 'post-trap-healthy',
        label: 'healthy',
        kind: 'example',
        partFilter: 1,
        input: 'ok',
        expectedPart1: '42',
        maxSteps: 5_000_000,
      },
    ];

    const res = await runner.runSuite(
      'b14',
      'part1:\n    fn down(n):\n        if n <= 0: return 0\n        return 1 + down(n - 1)\n    print(down(500))\n',
      cases,
    );

    expect(workers).toHaveLength(2);
    expect(workers[0]!.terminated).toBe(true);
    expect(workers[1]!.terminated).toBe(false);
    // Trapped worker #0 must NEVER call compiled.free(); clean worker #1 DOES call free().
    expect(freeCalls).toEqual([1]);
    expect(res.results).toHaveLength(2);
    expect(res.results[0]!.status).toBe('error');
    expect(res.results[0]!.runtimeError).toContain('Переполнение стека');
    expect(res.results[1]!.status).toBe('pass');
    expect(res.results[1]!.part1?.answer).toBe('42');

    // Also verify a poisoned handler directly rejects subsequent messages without touching WASM
    const directPosted: WorkerResponse[] = [];
    const checkSpy = vi.fn(() => JSON.stringify({ ok: true, diagnostics: [], generated_rust: '' }));
    const directHandler = createWasmWorkerHandler((m) => directPosted.push(m), {
      initSync: vi.fn() as unknown as WasmWorkerBindings['initSync'],
      lint_program: vi.fn(() => {
        throw new RangeError('Maximum call stack size exceeded');
      }),
      check_program: checkSpy,
      compile_program: vi.fn() as unknown as WasmWorkerBindings['compile_program'],
    });
    directHandler({ data: { type: 'INIT', reqId: 1, module: {} as WebAssembly.Module } } as MessageEvent<WorkerRequest>);
    directHandler({ data: { type: 'LINT', reqId: 2, blockName: 'x', source: 'part1:\n    pass' } } as MessageEvent<WorkerRequest>);
    directHandler({ data: { type: 'CHECK', reqId: 3, blockName: 'x', source: 'part1:\n    pass' } } as MessageEvent<WorkerRequest>);
    expect(checkSpy).not.toHaveBeenCalled();
    expect(directPosted[1]).toMatchObject({ type: 'WORKER_TRAP', reqId: 2, isStackOverflow: true });
    expect(directPosted[2]).toMatchObject({ type: 'WORKER_TRAP', reqId: 3 });

    runner.dispose();
  });

  it('dispatches *_project_json in wasm.worker and WasmWorkerRunner with clean fallback when absent', async () => {
    const lintProjectSpy = vi.fn(() =>
      JSON.stringify({ ok: true, block_name: 'main', diagnostics: [], symbols: [] }),
    );
    const checkProjectSpy = vi.fn(() =>
      JSON.stringify({ ok: true, diagnostics: [], generated_rust: 'fn main() {}' }),
    );
    const runProjectSpy = vi.fn(() =>
      JSON.stringify({
        ok: true,
        diagnostics: [],
        generated_rust: 'fn main() {}',
        setup_ms: 0,
        part1: null,
        part2: null,
        main_output: 'hello core\n',
        runtime_error: null,
      }),
    );
    const lintSingleSpy = vi.fn(() =>
      JSON.stringify({ ok: true, block_name: 'main', diagnostics: [], symbols: [] }),
    );
    const checkSingleSpy = vi.fn(() =>
      JSON.stringify({ ok: true, diagnostics: [], generated_rust: '// single' }),
    );
    const compileSingleSpy = vi.fn(() => ({
      check_json: () => JSON.stringify({ ok: true, diagnostics: [], generated_rust: '// single' }),
      run_case: () =>
        JSON.stringify({
          ok: true,
          diagnostics: [],
          generated_rust: '// single',
          setup_ms: 0,
          part1: { output: 'fallback-ok', ms: 0.1, interrupted: false },
          part2: null,
          runtime_error: null,
        }),
      free: vi.fn(),
    }));

    // 1. Project-capable WASM bindings: core profile / non-empty VFS files use *_project_json
    const posted: WorkerResponse[] = [];
    const handler = createWasmWorkerHandler((m) => posted.push(m), {
      initSync: vi.fn() as unknown as WasmWorkerBindings['initSync'],
      lint_program: lintSingleSpy,
      check_program: checkSingleSpy,
      compile_program: compileSingleSpy as unknown as WasmWorkerBindings['compile_program'],
      lint_project_json: lintProjectSpy,
      check_project_json: checkProjectSpy,
      run_project_json: runProjectSpy,
    });

    handler({ data: { type: 'INIT', reqId: 1, module: {} as WebAssembly.Module } } as MessageEvent<WorkerRequest>);
    const vfsFiles = { 'helper.aoc': 'pub fn ans() -> int:\n    return 99\n' };

    handler({
      data: {
        type: 'LINT',
        reqId: 2,
        blockName: 'day01',
        source: 'import ./helper\nfn main():\n    print("hello core")',
        profile: 'core',
        files: vfsFiles,
      } satisfies WorkerRequest,
    } as unknown as MessageEvent<WorkerRequest>);
    expect(lintProjectSpy).toHaveBeenCalledWith(
      'day01',
      'import ./helper\nfn main():\n    print("hello core")',
      JSON.stringify(vfsFiles),
      'core',
    );
    expect(lintSingleSpy).not.toHaveBeenCalled();

    handler({
      data: {
        type: 'CHECK',
        reqId: 3,
        blockName: 'day01',
        source: 'import ./helper',
        profile: 'aoc',
        files: vfsFiles,
      } satisfies WorkerRequest,
    } as unknown as MessageEvent<WorkerRequest>);
    expect(checkProjectSpy).toHaveBeenCalledWith('day01', 'import ./helper', JSON.stringify(vfsFiles), 'aoc');
    expect(checkSingleSpy).not.toHaveBeenCalled();

    handler({
      data: {
        type: 'RUN_SUITE',
        reqId: 4,
        blockName: 'day01',
        source: 'fn main():\n    print("hello core")',
        profile: 'core',
        files: vfsFiles,
        cases: [
          {
            id: 'c1',
            label: 'core',
            kind: 'example',
            partFilter: 1,
            input: 'abc',
            expectedPart1: 'hello core',
            maxSteps: 1000,
          },
        ],
      } satisfies WorkerRequest,
    } as unknown as MessageEvent<WorkerRequest>);

    expect(runProjectSpy).toHaveBeenCalledWith(
      'day01',
      'fn main():\n    print("hello core")',
      JSON.stringify(vfsFiles),
      'abc',
      1000,
      'core',
    );
    const caseDone = posted.find((m) => m.type === 'CASE_DONE');
    expect(caseDone?.type === 'CASE_DONE' && caseDone.result.part1?.answer).toBe('hello core');
    expect(caseDone?.type === 'CASE_DONE' && caseDone.result.status).toBe('pass');

    // 2. Fallback when *_project_json bindings are absent (pre-rebuild WASM package)
    class FallbackWorker {
      onmessage: ((event: MessageEvent<WorkerResponse>) => void) | null = null;
      private h: (ev: MessageEvent<WorkerRequest>) => void;
      constructor() {
        this.h = createWasmWorkerHandler(
          (msg) => queueMicrotask(() => this.onmessage?.({ data: msg } as MessageEvent<WorkerResponse>)),
          {
            initSync: vi.fn() as unknown as WasmWorkerBindings['initSync'],
            lint_program: lintSingleSpy,
            check_program: checkSingleSpy,
            compile_program: compileSingleSpy as unknown as WasmWorkerBindings['compile_program'],
          },
        );
      }
      postMessage(msg: WorkerRequest): void {
        queueMicrotask(() => this.h({ data: msg } as MessageEvent<WorkerRequest>));
      }
      terminate(): void {}
    }

    const runner = new WasmWorkerRunner({
      compiledModule: {} as WebAssembly.Module,
      workerFactory: () => new FallbackWorker() as unknown as Worker,
    });
    const lintRes = await runner.lint('day02', 'part1:\n    pass', {
      profile: 'core',
      files: vfsFiles,
    });
    expect(lintRes.ok).toBe(true);
    expect(lintSingleSpy).toHaveBeenCalledWith('day02', 'part1:\n    pass');

    const checkRes = await runner.check('day02', 'part1:\n    pass', {
      profile: 'core',
      files: vfsFiles,
    });
    expect(checkRes.generated_rust).toBe('// single');
    expect(checkSingleSpy).toHaveBeenCalledWith('day02', 'part1:\n    pass');

    const suiteRes = await runner.runSuite(
      'day02',
      'part1:\n    pass',
      [{ id: 'fb', label: 'fb', kind: 'example', partFilter: 1, input: '1', expectedPart1: 'fallback-ok', maxSteps: 100 }],
      { profile: 'core', files: vfsFiles },
    );
    expect(suiteRes.results[0]!.part1?.answer).toBe('fallback-ok');
    runner.dispose();
  });

  it('К-12: invalid vis schema drops vis with warning and delivers CASE_DONE without poisoning worker (both project & standard paths)', () => {
    const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {});
    try {
      const freeSpy = vi.fn();
      const checkSpy = vi.fn(() => JSON.stringify({ ok: true, diagnostics: [], generated_rust: 'fn main() {}' }));
      const invalidVisVersion = { version: 2, scenes: [] };
      const invalidVisUnknownOp = {
        version: 1,
        scenes: [
          {
            id: 1,
            name: 'S',
            section: 'part1',
            kind: 'plane',
            scale: '1:1',
            yAxis: 'up',
            showGrid: true,
            accumulate: true,
            groups: [],
            steps: [],
            items: [{ op: 'future_op_v99', bornStep: 1 }],
          },
        ],
      };

      const posted: WorkerResponse[] = [];
      const handler = createWasmWorkerHandler((m) => posted.push(m), {
        initSync: vi.fn() as unknown as WasmWorkerBindings['initSync'],
        lint_program: vi.fn(() => JSON.stringify({ ok: true, block_name: 'x', diagnostics: [], symbols: [] })),
        check_program: checkSpy,
        compile_program: vi.fn(() => ({
          check_json: () => JSON.stringify({ ok: true, diagnostics: [], generated_rust: 'fn main() {}' }),
          run_case: (input: string) => {
            if (input === 'bad-json') return '{not-json';
            return JSON.stringify({
              ok: true,
              diagnostics: [],
              generated_rust: 'fn main() {}',
              setup_ms: 0.2,
              part1: { output: '42\n', ms: 0.5, interrupted: false },
              part2: null,
              runtime_error: null,
              vis: input === 'v2' ? invalidVisVersion : invalidVisUnknownOp,
            });
          },
          free: freeSpy,
        })) as unknown as WasmWorkerBindings['compile_program'],
        check_project_json: vi.fn(() => JSON.stringify({ ok: true, diagnostics: [], generated_rust: 'fn main() {}' })),
        run_project_json: vi.fn((_b, _s, _f, input: string) => {
          if (input === 'bad-json') return '{not-json';
          return JSON.stringify({
            ok: true,
            diagnostics: [],
            generated_rust: 'fn main() {}',
            setup_ms: 0.1,
            part1: null,
            part2: null,
            main_output: 'core-ok\n',
            runtime_error: null,
            vis: invalidVisVersion,
          });
        }),
      });

      handler({ data: { type: 'INIT', reqId: 1, module: {} as WebAssembly.Module } } as MessageEvent<WorkerRequest>);

      // 1. Standard `compiled.run_case` path with invalid `vis` (`version: 2` and unknown `op`)
      handler({
        data: {
          type: 'RUN_SUITE',
          reqId: 2,
          blockName: 'day01',
          source: 'part1:\n    print(42)',
          cases: [
            { id: 'c-v2', label: 'v2', kind: 'example', partFilter: 1, input: 'v2', expectedPart1: '42', maxSteps: 1000 },
            { id: 'c-op', label: 'op', kind: 'example', partFilter: 1, input: 'op', expectedPart1: '42', maxSteps: 1000 },
          ],
        } satisfies WorkerRequest,
      } as unknown as MessageEvent<WorkerRequest>);

      expect(posted.some((m) => m.type === 'WORKER_TRAP')).toBe(false);
      const stdDone = posted.filter((m) => m.type === 'CASE_DONE' && m.reqId === 2);
      expect(stdDone).toHaveLength(2);
      for (const msg of stdDone) {
        expect(msg.type === 'CASE_DONE' && msg.result.status).toBe('pass');
        expect(msg.type === 'CASE_DONE' && msg.result.part1?.answer).toBe('42');
        expect(msg.type === 'CASE_DONE' && msg.result.vis).toBeNull();
      }
      expect(posted.some((m) => m.type === 'SUITE_DONE' && m.reqId === 2)).toBe(true);
      expect(freeSpy).toHaveBeenCalledTimes(1);

      // 2. Project `run_project_json` path with invalid `vis`
      handler({
        data: {
          type: 'RUN_SUITE',
          reqId: 3,
          blockName: 'main',
          source: 'fn main():\n    print("core-ok")',
          profile: 'core',
          cases: [
            { id: 'c-proj', label: 'proj', kind: 'example', partFilter: 1, input: 'v2', expectedPart1: 'core-ok', maxSteps: 1000 },
          ],
        } satisfies WorkerRequest,
      } as unknown as MessageEvent<WorkerRequest>);

      expect(posted.some((m) => m.type === 'WORKER_TRAP')).toBe(false);
      const projDone = posted.find((m) => m.type === 'CASE_DONE' && m.reqId === 3);
      expect(projDone?.type === 'CASE_DONE' && projDone.result.status).toBe('pass');
      expect(projDone?.type === 'CASE_DONE' && projDone.result.part1?.answer).toBe('core-ok');
      expect(projDone?.type === 'CASE_DONE' && projDone.result.vis).toBeNull();
      expect(posted.some((m) => m.type === 'SUITE_DONE' && m.reqId === 3)).toBe(true);
      expect(warnSpy).toHaveBeenCalledTimes(3);

      // 3. Non-vis malformed JSON emits ERROR (NOT WORKER_TRAP), frees compiled, and does NOT poison worker
      handler({
        data: {
          type: 'RUN_SUITE',
          reqId: 4,
          blockName: 'day01',
          source: 'part1:\n    print(42)',
          cases: [{ id: 'c-bad', label: 'bad', kind: 'example', partFilter: 1, input: 'bad-json', maxSteps: 1000 }],
        } satisfies WorkerRequest,
      } as unknown as MessageEvent<WorkerRequest>);
      expect(posted.some((m) => m.type === 'WORKER_TRAP')).toBe(false);
      expect(posted.some((m) => m.type === 'ERROR' && m.reqId === 4)).toBe(true);
      expect(freeSpy).toHaveBeenCalledTimes(2);

      // Subsequent CHECK succeeds because worker is NOT poisoned
      handler({
        data: { type: 'CHECK', reqId: 5, blockName: 'day01', source: 'part1:\n    pass' },
      } as MessageEvent<WorkerRequest>);
      expect(checkSpy).toHaveBeenCalledTimes(1);
      expect(posted.some((m) => m.type === 'CHECK_OK' && m.reqId === 5)).toBe(true);
    } finally {
      warnSpy.mockRestore();
    }
  });
});
