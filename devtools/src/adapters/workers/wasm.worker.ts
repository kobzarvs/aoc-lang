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
      skipCompiledEvent?: boolean;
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

let initialized = false;

function classifyTrap(err: unknown): { isTrap: boolean; isStackOverflow: boolean; message: string } {
  const message = err instanceof Error ? err.message : String(err);
  const isStackOverflow =
    err instanceof RangeError ||
    /call stack|stack size|too much recursion|maximum call stack/i.test(message);
  const isTrap =
    isStackOverflow ||
    err instanceof WebAssembly.RuntimeError ||
    /unreachable|memory access out of bounds|table index is out of bounds/i.test(message);
  return { isTrap, isStackOverflow, message };
}

function post(msg: WorkerResponse): void {
  self.postMessage(msg);
}

self.onmessage = (event: MessageEvent<WorkerRequest>) => {
  const req = event.data;
  try {
    if (req.type === 'INIT') {
      initSync({ module: req.module });
      initialized = true;
      post({ type: 'INIT_OK', reqId: req.reqId });
      return;
    }

    if (!initialized) {
      throw new Error('WASM module has not been initialized yet');
    }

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
      let trapped = false;
      try {
        compiled = compile_program(req.blockName, req.source);
        const check = CheckResultSchema.parse(JSON.parse(compiled.check_json()));
        if (!req.skipCompiledEvent) {
          post({ type: 'SUITE_COMPILED', reqId: req.reqId, check });
        }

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
            // NEVER call `compiled.free()` or `initSync` on a trapped wasm32 instance (`panic = "abort"`
            // leaves `__stack_pointer` and allocator state poisoned). Notify host to terminate & respawn.
            trapped = true;
            const info = classifyTrap(trapErr);
            post({
              type: 'WORKER_TRAP',
              reqId: req.reqId,
              caseId: tc.id,
              message: info.message,
              isStackOverflow: info.isStackOverflow,
            });
            return;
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
        if (!trapped) {
          compiled?.free();
        }
      }
    }
  } catch (err) {
    const info = classifyTrap(err);
    if (info.isTrap) {
      post({
        type: 'WORKER_TRAP',
        reqId: req.reqId,
        message: info.message,
        isStackOverflow: info.isStackOverflow,
      });
      return;
    }
    post({
      type: 'ERROR',
      reqId: req.reqId,
      message: info.message,
    });
  }
};
