import { compareAnswers, normalizeAnswerOutput } from '../../core/domain/answer';
import {
  CheckResultSchema,
  LintResultSchema,
  RunResultSchema,
  VisTraceSchema,
  type CaseExecutionResult,
  type CompileProfile,
  type ProjectFilesMap,
  type SuiteTestCaseInput,
} from '../../core/domain/schemas';
import * as wasmPkg from '../wasm-pkg/aoclang_wasm';
import {
  check_program,
  compile_program,
  initSync,
  lint_program,
  type CompiledProgram,
} from '../wasm-pkg/aoclang_wasm';

export type WorkerRequest =
  | { type: 'INIT'; reqId: number; module: WebAssembly.Module }
  | {
      type: 'LINT';
      reqId: number;
      blockName: string;
      source: string;
      profile?: CompileProfile;
      files?: ProjectFilesMap;
    }
  | {
      type: 'CHECK';
      reqId: number;
      blockName: string;
      source: string;
      profile?: CompileProfile;
      files?: ProjectFilesMap;
    }
  | {
      type: 'RUN_SUITE';
      reqId: number;
      blockName: string;
      source: string;
      cases: SuiteTestCaseInput[];
      skipCompiledEvent?: boolean;
      profile?: CompileProfile;
      files?: ProjectFilesMap;
    };

export type WorkerResponse =
  | { type: 'INIT_OK'; reqId: number }
  | { type: 'LINT_OK'; reqId: number; data: ReturnType<typeof LintResultSchema.parse> }
  | { type: 'CHECK_OK'; reqId: number; data: ReturnType<typeof CheckResultSchema.parse> }
  | { type: 'SUITE_COMPILED'; reqId: number; check: ReturnType<typeof CheckResultSchema.parse> }
  | { type: 'CASE_START'; reqId: number; caseId: string }
  | { type: 'CASE_DONE'; reqId: number; result: CaseExecutionResult }
  | { type: 'SUITE_DONE'; reqId: number }
  | {
      type: 'WORKER_TRAP';
      reqId: number;
      caseId?: string;
      message: string;
      isStackOverflow: boolean;
    }
  | { type: 'ERROR'; reqId: number; message: string };

export interface WasmWorkerBindings {
  initSync: typeof initSync;
  lint_program: typeof lint_program;
  check_program: typeof check_program;
  compile_program: typeof compile_program;
  lint_project_json?: (
    entry_name: string,
    source: string,
    files_json: string,
    profile?: string,
  ) => string;
  check_project_json?: (
    entry_name: string,
    source: string,
    files_json: string,
    profile?: string,
  ) => string;
  run_project_json?: (
    entry_name: string,
    source: string,
    files_json: string,
    input: string,
    max_steps: number,
    profile?: string,
  ) => string;
  run_project_part_json?: (
    entry_name: string,
    source: string,
    files_json: string,
    input: string,
    part_filter: number,
    max_steps: number,
    profile?: string,
  ) => string;
}

function getDefaultBindings(): WasmWorkerBindings {
  const dynamicPkg = wasmPkg as unknown as Partial<WasmWorkerBindings>;
  return {
    initSync,
    lint_program,
    check_program,
    compile_program,
    lint_project_json:
      typeof dynamicPkg.lint_project_json === 'function' ? dynamicPkg.lint_project_json : undefined,
    check_project_json:
      typeof dynamicPkg.check_project_json === 'function'
        ? dynamicPkg.check_project_json
        : undefined,
    run_project_json:
      typeof dynamicPkg.run_project_json === 'function' ? dynamicPkg.run_project_json : undefined,
    run_project_part_json:
      typeof dynamicPkg.run_project_part_json === 'function'
        ? dynamicPkg.run_project_part_json
        : undefined,
  };
}

function shouldUseProjectApi(profile?: CompileProfile, files?: ProjectFilesMap): boolean {
  const hasFiles = Boolean(files && Object.keys(files).length > 0);
  const isCustomProfile = Boolean(profile && profile !== 'aoc');
  return hasFiles || isCustomProfile;
}

function buildCaseExecutionResult(
  tc: SuiteTestCaseInput,
  runParsed: ReturnType<typeof RunResultSchema.parse>,
  profile: CompileProfile = 'aoc',
): CaseExecutionResult {
  const coreStdout = runParsed.main_output ?? runParsed.stdout ?? runParsed.output ?? null;
  let rawPart1: ReturnType<typeof RunResultSchema.parse>['part1'] = null;
  let rawPart2: ReturnType<typeof RunResultSchema.parse>['part2'] = null;
  if (profile === 'core') {
    const mainRun =
      runParsed.part1 ??
      (coreStdout !== null
        ? { output: coreStdout, ms: 0, interrupted: false }
        : null);
    if (tc.partFilter === 2) {
      rawPart2 = mainRun;
    } else {
      rawPart1 = mainRun;
    }
  } else {
    rawPart1 =
      tc.partFilter === 2
        ? null
        : (runParsed.part1 ??
          (coreStdout !== null
            ? { output: coreStdout, ms: 0, interrupted: false }
            : null));
    rawPart2 = tc.partFilter === 1 ? null : runParsed.part2;
  }

  const p1Ans = normalizeAnswerOutput(rawPart1?.output);
  const p2Ans = normalizeAnswerOutput(rawPart2?.output);

  const p1Matched =
    tc.expectedPart1 !== undefined ? compareAnswers(p1Ans, tc.expectedPart1) : undefined;
  const p2Matched =
    tc.expectedPart2 !== undefined ? compareAnswers(p2Ans, tc.expectedPart2) : undefined;

  let status: CaseExecutionResult['status'] = 'done';
  if (runParsed.runtime_error) {
    status = 'error';
  } else if (tc.kind === 'example') {
    const checks: boolean[] = [];
    if (tc.expectedPart1 !== undefined) checks.push(Boolean(p1Matched));
    if (tc.expectedPart2 !== undefined) checks.push(Boolean(p2Matched));
    if (checks.length > 0) {
      status = checks.every(Boolean) ? 'pass' : 'fail';
    }
  }

  return {
    caseId: tc.id,
    label: tc.label,
    kind: tc.kind,
    partFilter: tc.partFilter,
    status,
    setupMs: runParsed.setup_ms ?? 0,
    setupOutput: runParsed.setup_output ?? null,
    part1: rawPart1
      ? {
          output: rawPart1.output,
          answer: p1Ans,
          expected: tc.expectedPart1,
          matched: p1Matched,
          ms: rawPart1.ms,
          interrupted: rawPart1.interrupted,
        }
      : null,
    part2: rawPart2
      ? {
          output: rawPart2.output,
          answer: p2Ans,
          expected: tc.expectedPart2,
          matched: p2Matched,
          ms: rawPart2.ms,
          interrupted: rawPart2.interrupted,
        }
      : null,
    runtimeError: runParsed.runtime_error,
    runtimeErrorLine: runParsed.runtime_error_line ?? null,
    vis: runParsed.vis ?? null,
  };
}

function parseRunResultSafe(raw: string): ReturnType<typeof RunResultSchema.parse> {
  const json: unknown = JSON.parse(raw);
  const direct = RunResultSchema.safeParse(json);
  if (direct.success) {
    return direct.data;
  }
  if (
    json &&
    typeof json === 'object' &&
    'vis' in json &&
    (json as { vis?: unknown }).vis != null
  ) {
    const visCheck = VisTraceSchema.safeParse((json as { vis?: unknown }).vis);
    if (!visCheck.success) {
      const withoutVis = RunResultSchema.safeParse({
        ...(json as Record<string, unknown>),
        vis: null,
      });
      if (withoutVis.success) {
        console.warn(
          '[aoclang] Dropped invalid vis trace from WASM run result:',
          visCheck.error.message,
        );
        return withoutVis.data;
      }
    }
  }
  throw direct.error;
}

export function classifyTrap(err: unknown): {
  isTrap: boolean;
  isStackOverflow: boolean;
  message: string;
} {
  const message = err instanceof Error ? err.message : String(err);
  const isStackOverflow =
    err instanceof RangeError ||
    (err instanceof Error && err.name === 'InternalError' && /recursion/i.test(message)) ||
    /call stack|stack size|too much recursion|maximum call stack|stack overflow/i.test(message);
  const isTrap =
    isStackOverflow ||
    (typeof WebAssembly !== 'undefined' && err instanceof WebAssembly.RuntimeError) ||
    /unreachable|memory access out of bounds|table index is out of bounds/i.test(message);
  return { isTrap, isStackOverflow, message };
}

export function createWasmWorkerHandler(
  postFn: (msg: WorkerResponse) => void = (msg) => self.postMessage(msg),
  bindings: WasmWorkerBindings = getDefaultBindings(),
): (event: MessageEvent<WorkerRequest>) => void {
  let initialized = false;
  let poisoned = false;

  return (event: MessageEvent<WorkerRequest>) => {
    const req = event.data;
    try {
      if (req.type === 'INIT') {
        bindings.initSync({ module: req.module });
        initialized = true;
        poisoned = false;
        postFn({ type: 'INIT_OK', reqId: req.reqId });
        return;
      }

      if (!initialized) {
        throw new Error('WASM module has not been initialized yet');
      }

      if (poisoned) {
        postFn({
          type: 'WORKER_TRAP',
          reqId: req.reqId,
          message: 'WASM worker poisoned after previous trap',
          isStackOverflow: false,
        });
        return;
      }

      if (req.type === 'LINT') {
        const useProject =
          shouldUseProjectApi(req.profile, req.files) &&
          typeof bindings.lint_project_json === 'function';
        const raw = useProject
          ? bindings.lint_project_json!(
              req.blockName,
              req.source,
              JSON.stringify(req.files ?? {}),
              req.profile ?? 'aoc',
            )
          : bindings.lint_program(req.blockName, req.source);
        const parsed = LintResultSchema.parse(JSON.parse(raw));
        postFn({ type: 'LINT_OK', reqId: req.reqId, data: parsed });
        return;
      }

      if (req.type === 'CHECK') {
        const useProject =
          shouldUseProjectApi(req.profile, req.files) &&
          typeof bindings.check_project_json === 'function';
        const raw = useProject
          ? bindings.check_project_json!(
              req.blockName,
              req.source,
              JSON.stringify(req.files ?? {}),
              req.profile ?? 'aoc',
            )
          : bindings.check_program(req.blockName, req.source);
        const parsed = CheckResultSchema.parse(JSON.parse(raw));
        postFn({ type: 'CHECK_OK', reqId: req.reqId, data: parsed });
        return;
      }

      if (req.type === 'RUN_SUITE') {
        const useProject =
          shouldUseProjectApi(req.profile, req.files) &&
          typeof bindings.check_project_json === 'function' &&
          (typeof bindings.run_project_part_json === 'function' ||
            typeof bindings.run_project_json === 'function');

        if (useProject) {
          const filesJson = JSON.stringify(req.files ?? {});
          const profileArg = req.profile ?? 'aoc';
          const check = CheckResultSchema.parse(
            JSON.parse(
              bindings.check_project_json!(req.blockName, req.source, filesJson, profileArg),
            ),
          );
          if (!req.skipCompiledEvent) {
            postFn({ type: 'SUITE_COMPILED', reqId: req.reqId, check });
          }

          if (!check.ok) {
            postFn({ type: 'SUITE_DONE', reqId: req.reqId });
            return;
          }

          for (const tc of req.cases) {
            postFn({ type: 'CASE_START', reqId: req.reqId, caseId: tc.id });
            let raw: string;
            try {
              raw =
                typeof bindings.run_project_part_json === 'function'
                  ? bindings.run_project_part_json(
                      req.blockName,
                      req.source,
                      filesJson,
                      tc.input,
                      tc.partFilter,
                      tc.maxSteps,
                      profileArg,
                    )
                  : bindings.run_project_json!(
                      req.blockName,
                      req.source,
                      filesJson,
                      tc.input,
                      tc.maxSteps,
                      profileArg,
                    );
            } catch (trapErr) {
              const info = classifyTrap(trapErr);
              if (info.isTrap) {
                poisoned = true;
                postFn({
                  type: 'WORKER_TRAP',
                  reqId: req.reqId,
                  caseId: tc.id,
                  message: info.message,
                  isStackOverflow: info.isStackOverflow,
                });
                return;
              }
              throw trapErr;
            }

            const runParsed = parseRunResultSafe(raw);
            postFn({
              type: 'CASE_DONE',
              reqId: req.reqId,
              result: buildCaseExecutionResult(tc, runParsed, profileArg),
            });
          }

          postFn({ type: 'SUITE_DONE', reqId: req.reqId });
          return;
        }

        let compiled: CompiledProgram | null = null;
        let trapped = false;
        try {
          compiled = bindings.compile_program(req.blockName, req.source);
          let checkJson: string;
          try {
            checkJson = compiled.check_json();
          } catch (trapErr) {
            const info = classifyTrap(trapErr);
            if (info.isTrap) {
              trapped = true;
              poisoned = true;
              postFn({
                type: 'WORKER_TRAP',
                reqId: req.reqId,
                message: info.message,
                isStackOverflow: info.isStackOverflow,
              });
              return;
            }
            throw trapErr;
          }
          const check = CheckResultSchema.parse(JSON.parse(checkJson));
          if (!req.skipCompiledEvent) {
            postFn({ type: 'SUITE_COMPILED', reqId: req.reqId, check });
          }

          if (!check.ok) {
            postFn({ type: 'SUITE_DONE', reqId: req.reqId });
            return;
          }

          for (const tc of req.cases) {
            postFn({ type: 'CASE_START', reqId: req.reqId, caseId: tc.id });
            let raw: string;

            try {
              raw = compiled.run_case(tc.input, tc.partFilter, tc.maxSteps);
            } catch (trapErr) {
              const info = classifyTrap(trapErr);
              if (info.isTrap) {
                // NEVER call `compiled.free()` or `initSync` on a trapped wasm32 instance (`panic = "abort"`
                // leaves `__stack_pointer` and allocator state poisoned). Notify host to terminate & respawn.
                trapped = true;
                poisoned = true;
                postFn({
                  type: 'WORKER_TRAP',
                  reqId: req.reqId,
                  caseId: tc.id,
                  message: info.message,
                  isStackOverflow: info.isStackOverflow,
                });
                return;
              }
              throw trapErr;
            }

            const runParsed = parseRunResultSafe(raw);
            postFn({
              type: 'CASE_DONE',
              reqId: req.reqId,
              result: buildCaseExecutionResult(tc, runParsed, req.profile ?? 'aoc'),
            });
          }

          postFn({ type: 'SUITE_DONE', reqId: req.reqId });
        } finally {
          if (!trapped) {
            compiled?.free();
          }
        }
      }
    } catch (err) {
      const info = classifyTrap(err);
      if (info.isTrap) {
        poisoned = true;
        postFn({
          type: 'WORKER_TRAP',
          reqId: req.reqId,
          message: info.message,
          isStackOverflow: info.isStackOverflow,
        });
        return;
      }
      postFn({
        type: 'ERROR',
        reqId: req.reqId,
        message: info.message,
      });
    }
  };
}

if (typeof self !== 'undefined') {
  self.onmessage = createWasmWorkerHandler();
}
