// Shared WebAssembly worker runner for IdeWorkbench, Playground, and TryInPlayground.
// Caches the compiled WebAssembly.Module once per page while giving every component /
// TryInPlayground instance its own lazily-allocated Web Worker and AbortSignal cancellation.

export interface DiagnosticItem {
  line: number;
  col?: number;
  stage?: string;
  file?: string;
  message: string;
}

export interface PartResult {
  output: string;
  ms: number;
  interrupted?: boolean;
}

export interface CheckResult {
  ok: boolean;
  diagnostics: DiagnosticItem[];
  warnings?: DiagnosticItem[];
  generated_rust: string;
}

export type ProgramProfile = 'aoc' | 'core';

export interface RunResult {
  ok: boolean;
  diagnostics: DiagnosticItem[];
  warnings?: DiagnosticItem[];
  generated_rust: string;
  setup_ms?: number;
  setup_output?: string | null;
  main_output?: string | null;
  stdout?: string | null;
  output?: string | null;
  part1: PartResult | null;
  part2: PartResult | null;
  runtime_error: string | null;
  runtime_error_line?: number | null;
}

export interface WorkerFailure {
  stage: 'init' | 'trap' | 'cancelled';
  errorName: string;
  errorMessage: string;
}

export type WorkerRequestPayload =
  | {
      kind: 'check';
      name: string;
      source: string;
      profile?: ProgramProfile;
      filesJson?: string;
    }
  | {
      kind: 'run';
      name: string;
      source: string;
      input: string;
      maxSteps: number;
      profile?: ProgramProfile;
      filesJson?: string;
    };

interface WorkerResponseMessage {
  id: number;
  ok: boolean;
  json?: string;
  stage?: 'init' | 'trap';
  errorName?: string;
  errorMessage?: string;
}

export interface WasmRunnerOptions {
  wasmJsHref: string;
  wasmBgHref: string;
  wasmWorkerHref: string;
}

export interface ClassifiedWorkerFailure {
  kind: 'cancelled' | 'stack' | 'memory' | 'trap' | 'init';
  statusState: 'ready' | 'error';
  statusText: string;
  bannerText: string;
}

export interface WasmRunner {
  call(payload: WorkerRequestPayload, signal?: AbortSignal): Promise<string>;
  prewarm(): Promise<void>;
  terminate(failure?: WorkerFailure): void;
}

const compiledModuleCache = new Map<string, Promise<WebAssembly.Module>>();

export function getCompiledWasmModule(wasmBgHref: string): Promise<WebAssembly.Module> {
  let cached = compiledModuleCache.get(wasmBgHref);
  if (!cached) {
    cached = (async () => {
      const resp = await fetch(wasmBgHref);
      if (!resp.ok) {
        throw new Error(`HTTP ${resp.status} ${resp.statusText}`);
      }
      if (typeof WebAssembly.compileStreaming === 'function') {
        try {
          return await WebAssembly.compileStreaming(resp.clone());
        } catch {
          // Fallback to arrayBuffer compilation when MIME type is not application/wasm
        }
      }
      const bytes = await resp.arrayBuffer();
      return await WebAssembly.compile(bytes);
    })();
    cached.catch(() => {
      if (compiledModuleCache.get(wasmBgHref) === cached) {
        compiledModuleCache.delete(wasmBgHref);
      }
    });
    compiledModuleCache.set(wasmBgHref, cached);
  }
  return cached;
}

export function isWorkerFailure(err: unknown): err is WorkerFailure {
  return Boolean(err && typeof err === 'object' && 'stage' in err && 'errorMessage' in err);
}

export function createCancelledFailure(
  message = 'Выполнение остановлено пользователем'
): WorkerFailure {
  return {
    stage: 'cancelled',
    errorName: 'AbortError',
    errorMessage: message,
  };
}

function raceWithAbort<T>(promise: Promise<T>, signal?: AbortSignal): Promise<T> {
  if (!signal) return promise;
  if (signal.aborted) {
    return Promise.reject(createCancelledFailure());
  }
  return new Promise<T>((resolve, reject) => {
    const onAbort = () => {
      reject(createCancelledFailure());
    };
    signal.addEventListener('abort', onAbort, { once: true });
    promise.then(
      (value) => {
        signal.removeEventListener('abort', onAbort);
        resolve(value);
      },
      (err) => {
        signal.removeEventListener('abort', onAbort);
        reject(err);
      }
    );
  });
}

export function classifyWorkerFailure(
  err: unknown,
  wasmBgDisplayUrl?: string
): ClassifiedWorkerFailure {
  if (isWorkerFailure(err)) {
    if (err.stage === 'cancelled') {
      return {
        kind: 'cancelled',
        statusState: 'ready',
        statusText: 'Выполнение остановлено пользователем',
        bannerText:
          'Выполнение остановлено пользователем. Нажмите «Запустить», чтобы выполнить заново.',
      };
    }

    if (err.stage === 'trap') {
      const detail = `${err.errorName}: ${err.errorMessage}`;
      const isStack = /call stack|stack size|too much recursion/i.test(err.errorMessage);
      const isMemory =
        !isStack && /memory|allocation|grow|out of memory/i.test(err.errorMessage);

      if (isStack) {
        return {
          kind: 'stack',
          statusState: 'error',
          statusText: 'Переполнение стека WASM (воркер перезапущен)',
          bannerText: `Выполнение прервано переполнением стека (${detail} — превышена глубина рекурсии или стек WebAssembly). Изолированный воркер автоматически перезапущен.`,
        };
      }

      if (isMemory) {
        return {
          kind: 'memory',
          statusState: 'error',
          statusText: 'Нехватка памяти WASM (воркер перезапущен)',
          bannerText: `Выполнение прервано из-за нехватки памяти WebAssembly (${detail}). Изолированный воркер автоматически перезапущен.`,
        };
      }

      return {
        kind: 'trap',
        statusState: 'error',
        statusText: 'Аварийная остановка WASM (воркер перезапущен)',
        bannerText: `Выполнение прервано ловушкой WebAssembly (${detail} — внутренняя ловушка среды выполнения). Изолированный воркер автоматически перезапущен.`,
      };
    }

    return {
      kind: 'init',
      statusState: 'error',
      statusText: 'WASM-модуль недоступен',
      bannerText: wasmBgDisplayUrl
        ? `Не удалось загрузить WASM (${wasmBgDisplayUrl}): ${err.errorMessage}`
        : `Не удалось загрузить WASM: ${err.errorMessage}`,
    };
  }

  const msg = err instanceof Error ? err.message : String(err);
  return {
    kind: 'init',
    statusState: 'error',
    statusText: 'WASM-модуль недоступен',
    bannerText: `Не удалось инициализировать WASM: ${msg}`,
  };
}

export function createWasmRunner(opts: WasmRunnerOptions): WasmRunner {
  let activeWorker: Worker | null = null;
  let nextReqId = 1;
  const pendingReqs = new Map<
    number,
    {
      resolve: (json: string) => void;
      reject: (reason: WorkerFailure) => void;
      cleanup: () => void;
    }
  >();

  function terminate(failure?: WorkerFailure): void {
    if (activeWorker) {
      activeWorker.terminate();
      activeWorker = null;
    }
    if (pendingReqs.size > 0) {
      const entries = Array.from(pendingReqs.values());
      pendingReqs.clear();
      const reason = failure ?? createCancelledFailure();
      entries.forEach((entry) => {
        entry.cleanup();
        entry.reject(reason);
      });
    }
  }

  async function ensureWorker(signal?: AbortSignal): Promise<Worker> {
    if (signal?.aborted) {
      throw createCancelledFailure();
    }

    let wasmModule: WebAssembly.Module;
    try {
      wasmModule = await raceWithAbort(getCompiledWasmModule(opts.wasmBgHref), signal);
    } catch (err) {
      if (isWorkerFailure(err)) throw err;
      throw {
        stage: 'init',
        errorName: err instanceof Error ? err.name : 'Error',
        errorMessage: err instanceof Error ? err.message : String(err),
      } satisfies WorkerFailure;
    }

    // Re-check synchronously immediately after WASM fetch/compile completes.
    if (signal?.aborted) {
      throw createCancelledFailure();
    }

    if (!activeWorker) {
      let worker: Worker;
      try {
        worker = new Worker(opts.wasmWorkerHref, { type: 'module' });
      } catch (err) {
        throw {
          stage: 'init',
          errorName: err instanceof Error ? err.name : 'Error',
          errorMessage: err instanceof Error ? err.message : String(err),
        } satisfies WorkerFailure;
      }

      worker.addEventListener('message', (ev: MessageEvent<WorkerResponseMessage>) => {
        if (activeWorker !== worker) return;
        const msg = ev.data;
        if (!msg || typeof msg.id !== 'number') return;
        const pending = pendingReqs.get(msg.id);
        if (!pending) return;
        pendingReqs.delete(msg.id);
        pending.cleanup();

        if (msg.ok && typeof msg.json === 'string') {
          pending.resolve(msg.json);
        } else {
          const stage = msg.stage === 'init' ? 'init' : 'trap';
          const failure: WorkerFailure = {
            stage,
            errorName: msg.errorName || 'RuntimeError',
            errorMessage: msg.errorMessage || 'неизвестная ошибка WebAssembly',
          };
          terminate(failure);
          pending.reject(failure);
        }
      });

      worker.addEventListener('error', (ev: ErrorEvent) => {
        ev.preventDefault();
        if (activeWorker !== worker) return;
        terminate({
          stage: 'trap',
          errorName: 'WorkerError',
          errorMessage: ev.message || 'необработанное исключение в Web Worker',
        });
      });

      try {
        worker.postMessage({
          type: 'init',
          wasmJsUrl: opts.wasmJsHref,
          wasmBgUrl: opts.wasmBgHref,
          wasmModule,
        });
      } catch {
        // Fallback when browser disallows structured-cloning WebAssembly.Module
        worker.postMessage({
          type: 'init',
          wasmJsUrl: opts.wasmJsHref,
          wasmBgUrl: opts.wasmBgHref,
          wasmModule: null,
        });
      }

      activeWorker = worker;
    }

    return activeWorker;
  }

  async function call(payload: WorkerRequestPayload, signal?: AbortSignal): Promise<string> {
    const worker = await ensureWorker(signal);
    if (signal?.aborted) {
      throw createCancelledFailure();
    }

    const id = nextReqId++;
    return new Promise<string>((resolve, reject) => {
      const onAbort = () => {
        const entry = pendingReqs.get(id);
        if (!entry) return;
        pendingReqs.delete(id);
        const failure = createCancelledFailure();
        if (activeWorker === worker) {
          terminate(failure);
        }
        reject(failure);
      };

      const cleanup = () => {
        if (signal) {
          signal.removeEventListener('abort', onAbort);
        }
      };

      if (signal) {
        if (signal.aborted) {
          reject(createCancelledFailure());
          return;
        }
        signal.addEventListener('abort', onAbort, { once: true });
      }

      pendingReqs.set(id, { resolve, reject, cleanup });
      worker.postMessage({
        type: 'request',
        id,
        wasmJsUrl: opts.wasmJsHref,
        wasmBgUrl: opts.wasmBgHref,
        ...payload,
      });
    });
  }

  async function prewarm(): Promise<void> {
    await ensureWorker();
  }

  return { call, prewarm, terminate };
}
