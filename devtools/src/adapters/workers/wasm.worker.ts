import { compareAnswers, normalizeAnswerOutput } from '../../core/domain/answer';
import {
  CheckResultSchema,
  LintResultSchema,
  RunResultSchema,
  type CaseExecutionResult,
  type SuiteTestCaseInput,
} from '../../core/domain/schemas';
import {
  check_program,
  compile_program,
  initSync,
  lint_program,
  type CompiledProgram,
} from '../wasm-pkg/aoclang_wasm';

export type WorkerRequest =
  | { type: 'INIT'; reqId: number; module: WebAssembly.Module }
  | { type: 'LINT'; reqId: number; blockName: string; source: string }
  | { type: 'CHECK'; reqId: number; blockName: string; source: string }
  | {
      type: 'RUN_SUITE';
      reqId: number;
      blockName: string;
      source: string;
      cases: SuiteTestCaseInput[];
    };

export type WorkerResponse =
  | { type: 'INIT_OK'; reqId: number }
  | { type: 'LINT_OK'; reqId: number; data: ReturnType<typeof LintResultSchema.parse> }
  | { type: 'CHECK_OK'; reqId: number; data: ReturnType<typeof CheckResultSchema.parse> }
  | { type: 'SUITE_COMPILED'; reqId: number; check: ReturnType<typeof CheckResultSchema.parse> }
  | { type: 'CASE_START'; reqId: number; caseId: string }
  | { type: 'CASE_DONE'; reqId: number; result: CaseExecutionResult }
  | { type: 'SUITE_DONE'; reqId: number }
  | { type: 'ERROR'; reqId: number; message: string };

let cachedModule: WebAssembly.Module | null = null;
let initialized = false;

function ensureWasmReady(): void {
  if (!initialized) {
    if (!cachedModule) {
      throw new Error('WASM module has not been initialized yet');
    }
    initSync({ module: cachedModule });
    initialized = true;
  }
}

function recoverWasmInstance(): void {
  initialized = false;
  if (cachedModule) {
    initSync({ module: cachedModule });
    initialized = true;
  }
}

function post(msg: WorkerResponse): void {
  self.postMessage(msg);
}

self.onmessage = (event: MessageEvent<WorkerRequest>) => {
  const req = event.data;
  try {
    if (req.type === 'INIT') {
      cachedModule = req.module;
      initSync({ module: req.module });
      initialized = true;
      post({ type: 'INIT_OK', reqId: req.reqId });
      return;
    }

    ensureWasmReady();

    if (req.type === 'LINT') {
      const raw = lint_program(req.blockName, req.source);
      const parsed = LintResultSchema.parse(JSON.parse(raw));
      post({ type: 'LINT_OK', reqId: req.reqId, data: parsed });
      return;
    }

    if (req.type === 'CHECK') {
      const raw = check_program(req.blockName, req.source);
      const parsed = CheckResultSchema.parse(JSON.parse(raw));
      post({ type: 'CHECK_OK', reqId: req.reqId, data: parsed });
      return;
    }

    if (req.type === 'RUN_SUITE') {
      let compiled: CompiledProgram | null = null;
      try {
        compiled = compile_program(req.blockName, req.source);
        const check = CheckResultSchema.parse(JSON.parse(compiled.check_json()));
        post({ type: 'SUITE_COMPILED', reqId: req.reqId, check });

        if (!check.ok) {
          post({ type: 'SUITE_DONE', reqId: req.reqId });
          return;
        }

        for (const tc of req.cases) {
          post({ type: 'CASE_START', reqId: req.reqId, caseId: tc.id });
          let runParsed: ReturnType<typeof RunResultSchema.parse>;

          try {
            const raw = compiled.run_case(tc.input, tc.partFilter, tc.maxSteps);
            runParsed = RunResultSchema.parse(JSON.parse(raw));
          } catch (trapErr) {
            // Trap recovery (e.g. WebAssembly.RuntimeError unreachable / stack overflow)
            compiled.free();
            compiled = null;
            recoverWasmInstance();
            compiled = compile_program(req.blockName, req.source);

            const errMsg =
              trapErr instanceof Error
                ? `WASM trap (инстанс восстановлен): ${trapErr.message}`
                : 'Неожиданная ошибка WASM (инстанс восстановлен)';
            const failedResult: CaseExecutionResult = {
              caseId: tc.id,
              label: tc.label,
              kind: tc.kind,
              partFilter: tc.partFilter,
              status: 'error',
              setupMs: 0,
              setupOutput: null,
              part1: null,
              part2: null,
              runtimeError: errMsg,
              runtimeErrorLine: null,
            };
            post({ type: 'CASE_DONE', reqId: req.reqId, result: failedResult });
            continue;
          }

          const p1Ans = normalizeAnswerOutput(runParsed.part1?.output);
          const p2Ans = normalizeAnswerOutput(runParsed.part2?.output);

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

          const caseResult: CaseExecutionResult = {
            caseId: tc.id,
            label: tc.label,
            kind: tc.kind,
            partFilter: tc.partFilter,
            status,
            setupMs: runParsed.setup_ms ?? 0,
            setupOutput: runParsed.setup_output ?? null,
            part1: runParsed.part1
              ? {
                  output: runParsed.part1.output,
                  answer: p1Ans,
                  expected: tc.expectedPart1,
                  matched: p1Matched,
                  ms: runParsed.part1.ms,
                  interrupted: runParsed.part1.interrupted,
                }
              : null,
            part2: runParsed.part2
              ? {
                  output: runParsed.part2.output,
                  answer: p2Ans,
                  expected: tc.expectedPart2,
                  matched: p2Matched,
                  ms: runParsed.part2.ms,
                  interrupted: runParsed.part2.interrupted,
                }
              : null,
            runtimeError: runParsed.runtime_error,
            runtimeErrorLine: runParsed.runtime_error_line ?? null,
          };

          post({ type: 'CASE_DONE', reqId: req.reqId, result: caseResult });
        }

        post({ type: 'SUITE_DONE', reqId: req.reqId });
      } finally {
        compiled?.free();
      }
    }
  } catch (err) {
    if (err instanceof WebAssembly.RuntimeError) {
      recoverWasmInstance();
    }
    post({
      type: 'ERROR',
      reqId: req.reqId,
      message: err instanceof Error ? err.message : String(err),
    });
  }
};
