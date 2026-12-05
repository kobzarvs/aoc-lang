import type {
  CaseExecutionResult,
  SuiteTestCaseInput,
  WasmCheckResult,
  WasmLintResult,
} from '../core/domain/schemas';
import type { IWasmRunner, SuiteRunHandlers } from '../core/ports';
import type { WorkerRequest, WorkerResponse } from './workers/wasm.worker';
import WasmWorker from './workers/wasm.worker?worker';

function resolveWasmUrl(): string {
  if (typeof chrome !== 'undefined' && chrome.runtime && typeof chrome.runtime.getURL === 'function') {
    const ver =
      typeof chrome.runtime.getManifest === 'function'
        ? chrome.runtime.getManifest().version
        : '0.2.0';
    return `${chrome.runtime.getURL('wasm/aoclang_wasm_bg.wasm')}?v=${encodeURIComponent(ver)}`;
  }
  return '/wasm/aoclang_wasm_bg.wasm';
}

interface PendingRequest {
  kind: 'INIT' | 'LINT' | 'CHECK' | 'RUN_SUITE';
  resolve: (value: unknown) => void;
  reject: (reason?: unknown) => void;
  handlers?: SuiteRunHandlers;
  suiteCheck?: WasmCheckResult;
  suiteResults?: CaseExecutionResult[];
}

export class WasmWorkerRunner implements IWasmRunner {
  private worker: Worker | null = null;
  private compiledModule: WebAssembly.Module | null = null;
  private initPromise: Promise<void> | null = null;
  private nextReqId = 1;
  private readonly pending = new Map<number, PendingRequest>();

  async init(): Promise<void> {
    if (this.initPromise) return this.initPromise;
    this.initPromise = this.bootstrap();
    return this.initPromise;
  }

  private async bootstrap(): Promise<void> {
    if (!this.compiledModule) {
      const wasmUrl = resolveWasmUrl();
      const response = await fetch(wasmUrl, { cache: 'no-store' });
      if (!response.ok) {
        throw new Error(`Не удалось загрузить WASM (${response.status}): ${wasmUrl}`);
      }
      if (typeof WebAssembly.compileStreaming === 'function') {
        try {
          this.compiledModule = await WebAssembly.compileStreaming(response.clone());
        } catch {
          const buf = await response.arrayBuffer();
          this.compiledModule = await WebAssembly.compile(buf);
        }
      } else {
        const buf = await response.arrayBuffer();
        this.compiledModule = await WebAssembly.compile(buf);
      }
    }
    await this.spawnFreshWorker();
  }

  private async spawnFreshWorker(): Promise<void> {
    if (!this.compiledModule) {
      throw new Error('WASM module not compiled');
    }
    if (this.worker) {
      this.worker.terminate();
      this.worker = null;
    }

    const worker = new WasmWorker();
    worker.onmessage = (event: MessageEvent<WorkerResponse>) => this.handleMessage(event.data);
    worker.onerror = (event: ErrorEvent) => {
      const err = new Error(event.message || 'Ошибка Web Worker WASM');
      this.rejectAll(err);
    };
    this.worker = worker;

    const reqId = this.nextReqId++;
    await new Promise<void>((resolve, reject) => {
      this.pending.set(reqId, {
        kind: 'INIT',
        resolve: () => resolve(),
        reject,
      });
      worker.postMessage({
        type: 'INIT',
        reqId,
        module: this.compiledModule!,
      } satisfies WorkerRequest);
    });
  }

  private handleMessage(msg: WorkerResponse): void {
    const entry = this.pending.get(msg.reqId);
    if (!entry) return;

    if (msg.type === 'INIT_OK') {
      this.pending.delete(msg.reqId);
      entry.resolve(undefined);
      return;
    }

    if (msg.type === 'LINT_OK') {
      this.pending.delete(msg.reqId);
      entry.resolve(msg.data);
      return;
    }

    if (msg.type === 'CHECK_OK') {
      this.pending.delete(msg.reqId);
      entry.resolve(msg.data);
      return;
    }

    if (msg.type === 'SUITE_COMPILED') {
      entry.suiteCheck = msg.check;
      entry.handlers?.onCompiled?.(msg.check);
      return;
    }

    if (msg.type === 'CASE_START') {
      entry.handlers?.onCaseStart?.(msg.caseId);
      return;
    }

    if (msg.type === 'CASE_DONE') {
      entry.suiteResults?.push(msg.result);
      entry.handlers?.onCaseDone?.(msg.result);
      return;
    }

    if (msg.type === 'SUITE_DONE') {
      this.pending.delete(msg.reqId);
      entry.resolve({
        check: entry.suiteCheck ?? { ok: false, diagnostics: [], generated_rust: '' },
        results: entry.suiteResults ?? [],
        cancelled: false,
      });
      return;
    }

    if (msg.type === 'ERROR') {
      this.pending.delete(msg.reqId);
      entry.reject(new Error(msg.message));
    }
  }

  private rejectAll(err: Error): void {
    for (const [id, entry] of this.pending.entries()) {
      this.pending.delete(id);
      if (entry.kind === 'RUN_SUITE') {
        entry.resolve({
          check: entry.suiteCheck ?? { ok: false, diagnostics: [], generated_rust: '' },
          results: entry.suiteResults ?? [],
          cancelled: true,
        });
      } else {
        entry.reject(err);
      }
    }
  }

  async lint(blockName: string, source: string): Promise<WasmLintResult> {
    await this.init();
    const reqId = this.nextReqId++;
    return new Promise<WasmLintResult>((resolve, reject) => {
      this.pending.set(reqId, {
        kind: 'LINT',
        resolve: (v) => resolve(v as WasmLintResult),
        reject,
      });
      this.worker!.postMessage({
        type: 'LINT',
        reqId,
        blockName,
        source,
      } satisfies WorkerRequest);
    });
  }

  async check(blockName: string, source: string): Promise<WasmCheckResult> {
    await this.init();
    const reqId = this.nextReqId++;
    return new Promise<WasmCheckResult>((resolve, reject) => {
      this.pending.set(reqId, {
        kind: 'CHECK',
        resolve: (v) => resolve(v as WasmCheckResult),
        reject,
      });
      this.worker!.postMessage({
        type: 'CHECK',
        reqId,
        blockName,
        source,
      } satisfies WorkerRequest);
    });
  }

  async runSuite(
    blockName: string,
    source: string,
    cases: SuiteTestCaseInput[],
    handlers?: SuiteRunHandlers,
  ): Promise<{
    check: WasmCheckResult;
    results: CaseExecutionResult[];
    cancelled: boolean;
  }> {
    await this.init();
    const reqId = this.nextReqId++;
    return new Promise((resolve, reject) => {
      this.pending.set(reqId, {
        kind: 'RUN_SUITE',
        resolve: (v) =>
          resolve(
            v as {
              check: WasmCheckResult;
              results: CaseExecutionResult[];
              cancelled: boolean;
            },
          ),
        reject,
        handlers,
        suiteResults: [],
      });
      this.worker!.postMessage({
        type: 'RUN_SUITE',
        reqId,
        blockName,
        source,
        cases,
      } satisfies WorkerRequest);
    });
  }

  /**
   * Immediately terminates the running WASM Worker (`<1ms` kill even on `while true: pass`)
   * and respawns a warm replacement worker from the cached `WebAssembly.Module` (`<3ms`).
   */
  kill(): void {
    if (this.worker) {
      this.worker.terminate();
      this.worker = null;
    }

    for (const [id, entry] of this.pending.entries()) {
      this.pending.delete(id);
      if (entry.kind === 'RUN_SUITE') {
        entry.resolve({
          check: entry.suiteCheck ?? { ok: true, diagnostics: [], generated_rust: '' },
          results: entry.suiteResults ?? [],
          cancelled: true,
        });
      } else {
        entry.reject(new Error('Выполнение остановлено пользователем'));
      }
    }

    if (this.compiledModule) {
      this.initPromise = this.spawnFreshWorker();
    } else {
      this.initPromise = null;
    }
  }

  dispose(): void {
    if (this.worker) {
      this.worker.terminate();
      this.worker = null;
    }
    this.pending.clear();
    this.initPromise = null;
  }
}
