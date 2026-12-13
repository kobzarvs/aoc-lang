import type {
  CaseExecutionResult,
  CompileProfile,
  ProjectFilesMap,
  SuiteTestCaseInput,
  WasmCheckResult,
  WasmLintResult,
} from '../core/domain/schemas';
import type { IWasmRunner, SuiteRunHandlers, WasmProjectOptions } from '../core/ports';
import type { WorkerRequest, WorkerResponse } from './workers/wasm.worker';
import WasmWorker from './workers/wasm.worker?worker';

const DEFAULT_INIT_TIMEOUT_MS = 10_000;
const DEFAULT_LINT_CHECK_TIMEOUT_MS = 5_000;
const DEFAULT_CASE_TIMEOUT_MS = 30_000;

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

export interface WasmWorkerRunnerOptions {
  workerFactory?: () => Worker;
  compiledModule?: WebAssembly.Module;
  initTimeoutMs?: number;
  lintCheckTimeoutMs?: number;
  caseTimeoutMs?: number;
}

interface PendingRequest {
  kind: 'INIT' | 'LINT' | 'CHECK' | 'RUN_SUITE';
  resolve: (value: unknown) => void;
  reject: (reason?: unknown) => void;
  timeoutId?: ReturnType<typeof setTimeout>;
  handlers?: SuiteRunHandlers;
  suiteTimeoutMs?: number;
  suiteBlockName?: string;
  suiteSource?: string;
  suiteProfile?: CompileProfile;
  suiteFiles?: ProjectFilesMap;
  suiteCases?: SuiteTestCaseInput[];
  suiteCheck?: WasmCheckResult;
  suiteResults?: CaseExecutionResult[];
}

function formatTrapMessage(message: string, isStackOverflow: boolean): string {
  if (isStackOverflow) {
    return 'Переполнение стека вызовов WASM (слишком глубокая рекурсия · воркер перезапущен)';
  }
  return message
    ? `WASM trap (воркер перезапущен): ${message}`
    : 'Неожиданная ловушка WASM (воркер перезапущен)';
}

export class WasmWorkerRunner implements IWasmRunner {
  private worker: Worker | null = null;
  private workerInitialized = false;
  private compiledModule: WebAssembly.Module | null = null;
  private initPromise: Promise<void> | null = null;
  private nextReqId = 1;
  private epoch = 0;
  private disposed = false;
  private readonly pending = new Map<number, PendingRequest>();
  private readonly respawningSuites = new Set<PendingRequest>();
  private readonly workerFactory: () => Worker;
  private readonly initTimeoutMs: number;
  private readonly lintCheckTimeoutMs: number;
  private readonly caseTimeoutMs: number;

  constructor(options: WasmWorkerRunnerOptions = {}) {
    this.workerFactory = options.workerFactory ?? (() => new WasmWorker());
    this.compiledModule = options.compiledModule ?? null;
    this.initTimeoutMs = options.initTimeoutMs ?? DEFAULT_INIT_TIMEOUT_MS;
    this.lintCheckTimeoutMs = options.lintCheckTimeoutMs ?? DEFAULT_LINT_CHECK_TIMEOUT_MS;
    this.caseTimeoutMs = options.caseTimeoutMs ?? DEFAULT_CASE_TIMEOUT_MS;
  }

  async init(): Promise<void> {
    if (this.disposed) {
      throw new Error('WasmWorkerRunner disposed');
    }
    if (this.initPromise) return this.initPromise;
    this.initPromise = this.bootstrap().catch((err) => {
      this.initPromise = null;
      throw err;
    });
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

  private clearTimeoutFor(entry: PendingRequest): void {
    if (entry.timeoutId !== undefined) {
      globalThis.clearTimeout(entry.timeoutId);
      entry.timeoutId = undefined;
    }
  }

  private hasActiveSuiteRun(): boolean {
    if (this.respawningSuites.size > 0) return true;
    for (const entry of this.pending.values()) {
      if (entry.kind === 'RUN_SUITE') return true;
    }
    return false;
  }

  private armTimeout(reqId: number, entry: PendingRequest, ms: number, label: string): void {
    this.clearTimeoutFor(entry);
    entry.timeoutId = globalThis.setTimeout(() => {
      const current = this.pending.get(reqId);
      if (!current) return;
      this.pending.delete(reqId);
      this.clearTimeoutFor(current);
      const timeoutErr = new Error(`Превышено время ожидания WASM (${label}, ${ms} мс)`);
      // Н-01: LINT / CHECK timeout must NEVER terminate an active worker or abort RUN_SUITE.
      if (current.kind === 'LINT' || current.kind === 'CHECK') {
        current.reject(timeoutErr);
        return;
      }
      this.terminateCurrentWorker();
      current.reject(timeoutErr);
      this.rejectAll(timeoutErr);
      this.scheduleWarmRespawn();
    }, ms);
  }

  private terminateCurrentWorker(): void {
    this.workerInitialized = false;
    if (this.worker) {
      this.worker.onmessage = null;
      this.worker.onerror = null;
      this.worker.terminate();
      this.worker = null;
    }
  }

  private scheduleWarmRespawn(): void {
    if (this.disposed) {
      this.initPromise = null;
      return;
    }
    if (this.compiledModule) {
      this.initPromise = this.spawnFreshWorker().catch(() => {
        this.initPromise = null;
      });
    } else {
      this.initPromise = null;
    }
  }

  private async spawnFreshWorker(): Promise<void> {
    if (this.disposed) {
      throw new Error('WasmWorkerRunner disposed');
    }
    if (!this.compiledModule) {
      throw new Error('WASM module not compiled');
    }
    this.terminateCurrentWorker();

    const worker = this.workerFactory();
    worker.onmessage = (event: MessageEvent<WorkerResponse>) => this.handleMessage(worker, event.data);
    worker.onerror = (event: ErrorEvent) => {
      if (this.worker !== worker) return;
      const err = new Error(event.message || 'Ошибка Web Worker WASM');
      this.terminateCurrentWorker();
      this.rejectAll(err);
      this.scheduleWarmRespawn();
    };
    this.worker = worker;
    this.workerInitialized = false;

    const reqId = this.nextReqId++;
    await new Promise<void>((resolve, reject) => {
      const entry: PendingRequest = {
        kind: 'INIT',
        resolve: () => resolve(),
        reject,
      };
      this.pending.set(reqId, entry);
      this.armTimeout(reqId, entry, this.initTimeoutMs, 'инициализация');
      try {
        worker.postMessage({
          type: 'INIT',
          reqId,
          module: this.compiledModule!,
        } satisfies WorkerRequest);
      } catch (err) {
        this.pending.delete(reqId);
        this.clearTimeoutFor(entry);
        this.terminateCurrentWorker();
        reject(err);
      }
    });
  }

  private handleWorkerTrap(
    reqId: number,
    entry: PendingRequest,
    caseId: string | undefined,
    rawMessage: string,
    isStackOverflow: boolean,
  ): void {
    this.pending.delete(reqId);
    this.clearTimeoutFor(entry);
    this.terminateCurrentWorker();

    const trapMessage = formatTrapMessage(rawMessage, isStackOverflow);

    // Reject any unrelated requests that were queued on the dead worker
    for (const [otherId, otherEntry] of Array.from(this.pending.entries())) {
      this.pending.delete(otherId);
      this.clearTimeoutFor(otherEntry);
      if (otherEntry.kind === 'RUN_SUITE') {
        otherEntry.resolve({
          check: otherEntry.suiteCheck ?? { ok: false, diagnostics: [], generated_rust: '' },
          results: otherEntry.suiteResults ?? [],
          cancelled: true,
        });
      } else {
        otherEntry.reject(new Error(trapMessage));
      }
    }

    if (
      entry.kind === 'RUN_SUITE' &&
      caseId &&
      entry.suiteCases &&
      entry.suiteBlockName !== undefined &&
      entry.suiteSource !== undefined
    ) {
      const trappedIdx = entry.suiteCases.findIndex((c) => c.id === caseId);
      const trappedCase = trappedIdx >= 0 ? entry.suiteCases[trappedIdx] : undefined;
      if (trappedCase) {
        const failedResult: CaseExecutionResult = {
          caseId: trappedCase.id,
          label: trappedCase.label,
          kind: trappedCase.kind,
          partFilter: trappedCase.partFilter,
          status: 'error',
          setupMs: 0,
          setupOutput: null,
          part1: null,
          part2: null,
          runtimeError: trapMessage,
          runtimeErrorLine: null,
        };
        entry.suiteResults?.push(failedResult);
        entry.handlers?.onCaseDone?.(failedResult);
      }

      const remainingCases =
        trappedIdx >= 0 ? entry.suiteCases.slice(trappedIdx + 1) : [];
      const capturedEpoch = this.epoch;
      this.respawningSuites.add(entry);

      const respawnPromise = this.spawnFreshWorker();
      this.initPromise = respawnPromise.catch(() => {
        this.initPromise = null;
      });

      void respawnPromise.then(
        () => {
          if (!this.respawningSuites.delete(entry)) return;
          if (this.disposed) {
            entry.reject(new Error('WasmWorkerRunner disposed'));
            return;
          }
          if (capturedEpoch !== this.epoch || !this.worker) {
            entry.resolve({
              check: entry.suiteCheck ?? { ok: true, diagnostics: [], generated_rust: '' },
              results: entry.suiteResults ?? [],
              cancelled: true,
            });
            return;
          }
          if (remainingCases.length === 0) {
            entry.resolve({
              check: entry.suiteCheck ?? { ok: true, diagnostics: [], generated_rust: '' },
              results: entry.suiteResults ?? [],
              cancelled: false,
            });
            return;
          }

          const nextReqId = this.nextReqId++;
          entry.suiteCases = remainingCases;
          this.pending.set(nextReqId, entry);
          this.armTimeout(
            nextReqId,
            entry,
            entry.suiteTimeoutMs ?? this.caseTimeoutMs,
            'выполнение теста',
          );
          this.worker.postMessage({
            type: 'RUN_SUITE',
            reqId: nextReqId,
            blockName: entry.suiteBlockName!,
            source: entry.suiteSource!,
            cases: remainingCases,
            skipCompiledEvent: Boolean(entry.suiteCheck),
            profile: entry.suiteProfile,
            files: entry.suiteFiles,
          } satisfies WorkerRequest);
        },
        (respawnErr) => {
          if (!this.respawningSuites.delete(entry)) return;
          if (this.disposed) {
            entry.reject(
              respawnErr instanceof Error ? respawnErr : new Error('WasmWorkerRunner disposed'),
            );
            return;
          }
          if (capturedEpoch !== this.epoch) {
            entry.resolve({
              check: entry.suiteCheck ?? { ok: true, diagnostics: [], generated_rust: '' },
              results: entry.suiteResults ?? [],
              cancelled: true,
            });
            return;
          }
          entry.reject(
            respawnErr instanceof Error
              ? respawnErr
              : new Error('Не удалось перезапустить WASM-воркер после ловушки'),
          );
        },
      );
      return;
    }

    entry.reject(new Error(trapMessage));
    this.scheduleWarmRespawn();
  }

  private handleMessage(sourceWorker: Worker, msg: WorkerResponse): void {
    if (sourceWorker !== this.worker) return;
    const entry = this.pending.get(msg.reqId);
    if (msg.type === 'WORKER_TRAP') {
      if (entry) {
        this.handleWorkerTrap(
          msg.reqId,
          entry,
          msg.caseId,
          msg.message,
          msg.isStackOverflow,
        );
      } else {
        this.terminateCurrentWorker();
        const trapErr = new Error(formatTrapMessage(msg.message, msg.isStackOverflow));
        this.rejectAll(trapErr);
        this.scheduleWarmRespawn();
      }
      return;
    }
    if (!entry) return;

    if (msg.type === 'INIT_OK') {
      this.pending.delete(msg.reqId);
      this.clearTimeoutFor(entry);
      this.workerInitialized = true;
      entry.resolve(undefined);
      return;
    }

    if (msg.type === 'LINT_OK') {
      this.pending.delete(msg.reqId);
      this.clearTimeoutFor(entry);
      entry.resolve(msg.data);
      return;
    }

    if (msg.type === 'CHECK_OK') {
      this.pending.delete(msg.reqId);
      this.clearTimeoutFor(entry);
      entry.resolve(msg.data);
      return;
    }

    if (msg.type === 'SUITE_COMPILED') {
      entry.suiteCheck = msg.check;
      this.armTimeout(
        msg.reqId,
        entry,
        entry.suiteTimeoutMs ?? this.caseTimeoutMs,
        'выполнение теста',
      );
      entry.handlers?.onCompiled?.(msg.check);
      return;
    }

    if (msg.type === 'CASE_START') {
      this.armTimeout(
        msg.reqId,
        entry,
        entry.suiteTimeoutMs ?? this.caseTimeoutMs,
        `тест ${msg.caseId}`,
      );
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
      this.clearTimeoutFor(entry);
      entry.resolve({
        check: entry.suiteCheck ?? { ok: false, diagnostics: [], generated_rust: '' },
        results: entry.suiteResults ?? [],
        cancelled: false,
      });
      return;
    }

    if (msg.type === 'ERROR') {
      this.pending.delete(msg.reqId);
      this.clearTimeoutFor(entry);
      if (entry.kind === 'INIT') {
        this.terminateCurrentWorker();
      }
      entry.reject(new Error(msg.message));
    }
  }

  private rejectAll(err: Error): void {
    for (const [id, entry] of Array.from(this.pending.entries())) {
      this.pending.delete(id);
      this.clearTimeoutFor(entry);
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

  async lint(
    blockName: string,
    source: string,
    options?: WasmProjectOptions,
  ): Promise<WasmLintResult> {
    if (this.disposed) {
      throw new Error('WasmWorkerRunner disposed');
    }
    if (this.hasActiveSuiteRun()) {
      throw new Error('Проверка типов отложена на время выполнения запуска');
    }
    await this.init();
    if (this.disposed) {
      throw new Error('WasmWorkerRunner disposed');
    }
    if (this.hasActiveSuiteRun()) {
      throw new Error('Проверка типов отложена на время выполнения запуска');
    }
    if (!this.worker || !this.workerInitialized) await this.spawnFreshWorker();
    const reqId = this.nextReqId++;
    const filesCopy = options?.files ? { ...options.files } : undefined;
    return new Promise<WasmLintResult>((resolve, reject) => {
      const entry: PendingRequest = {
        kind: 'LINT',
        resolve: (v) => resolve(v as WasmLintResult),
        reject,
      };
      this.pending.set(reqId, entry);
      this.armTimeout(reqId, entry, this.lintCheckTimeoutMs, 'проверка типов');
      this.worker!.postMessage({
        type: 'LINT',
        reqId,
        blockName,
        source,
        profile: options?.profile,
        files: filesCopy,
      } satisfies WorkerRequest);
    });
  }

  async check(
    blockName: string,
    source: string,
    options?: WasmProjectOptions,
  ): Promise<WasmCheckResult> {
    if (this.disposed) {
      throw new Error('WasmWorkerRunner disposed');
    }
    await this.init();
    if (this.disposed) {
      throw new Error('WasmWorkerRunner disposed');
    }
    if (!this.worker || !this.workerInitialized) await this.spawnFreshWorker();
    const reqId = this.nextReqId++;
    const filesCopy = options?.files ? { ...options.files } : undefined;
    return new Promise<WasmCheckResult>((resolve, reject) => {
      const entry: PendingRequest = {
        kind: 'CHECK',
        resolve: (v) => resolve(v as WasmCheckResult),
        reject,
      };
      this.pending.set(reqId, entry);
      this.armTimeout(reqId, entry, this.lintCheckTimeoutMs, 'генерация Rust');
      this.worker!.postMessage({
        type: 'CHECK',
        reqId,
        blockName,
        source,
        profile: options?.profile,
        files: filesCopy,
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
    if (this.disposed) {
      throw new Error('WasmWorkerRunner disposed');
    }
    await this.init();
    if (this.disposed) {
      throw new Error('WasmWorkerRunner disposed');
    }
    if (!this.worker || !this.workerInitialized) await this.spawnFreshWorker();
    const reqId = this.nextReqId++;
    const filesCopy = handlers?.files ? { ...handlers.files } : undefined;
    return new Promise((resolve, reject) => {
      const entry: PendingRequest = {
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
        suiteTimeoutMs: handlers?.caseTimeoutMs,
        suiteBlockName: blockName,
        suiteSource: source,
        suiteProfile: handlers?.profile,
        suiteFiles: filesCopy,
        suiteCases: cases.slice(),
        suiteResults: [],
      };
      this.pending.set(reqId, entry);
      this.armTimeout(
        reqId,
        entry,
        entry.suiteTimeoutMs ?? this.caseTimeoutMs,
        'компиляция и запуск',
      );
      this.worker!.postMessage({
        type: 'RUN_SUITE',
        reqId,
        blockName,
        source,
        cases,
        profile: handlers?.profile,
        files: filesCopy,
      } satisfies WorkerRequest);
    });
  }

  /**
   * Immediately terminates the running WASM Worker (`<1ms` kill even on `while true: pass`)
   * and respawns a warm replacement worker from the cached `WebAssembly.Module` (`<3ms`).
   */
  kill(): void {
    this.epoch += 1;
    this.terminateCurrentWorker();

    for (const entry of Array.from(this.respawningSuites)) {
      this.respawningSuites.delete(entry);
      entry.resolve({
        check: entry.suiteCheck ?? { ok: true, diagnostics: [], generated_rust: '' },
        results: entry.suiteResults ?? [],
        cancelled: true,
      });
    }

    for (const [id, entry] of Array.from(this.pending.entries())) {
      this.pending.delete(id);
      this.clearTimeoutFor(entry);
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

    this.scheduleWarmRespawn();
  }

  dispose(): void {
    this.disposed = true;
    this.epoch += 1;
    this.terminateCurrentWorker();
    const disposeErr = new Error('WasmWorkerRunner disposed');
    for (const entry of Array.from(this.respawningSuites)) {
      this.respawningSuites.delete(entry);
      entry.reject(disposeErr);
    }
    for (const [id, entry] of Array.from(this.pending.entries())) {
      this.pending.delete(id);
      this.clearTimeoutFor(entry);
      entry.reject(disposeErr);
    }
    this.initPromise = null;
  }
}
