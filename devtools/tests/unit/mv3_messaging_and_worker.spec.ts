import { describe, expect, it, vi } from 'vitest';
import { ChromeAocPageClient } from '@/adapters/chromeAocPageClient';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import { MockAocPageClient } from '@/adapters/mockAocPageClient';
import { WasmWorkerRunner } from '@/adapters/wasmWorkerRunner';
import type { WorkerRequest, WorkerResponse } from '@/adapters/workers/wasm.worker';
import { PageMessageSchema, type SuiteTestCaseInput } from '@/core/domain/schemas';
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
});
