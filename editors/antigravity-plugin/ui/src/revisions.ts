import type { AoclangPayload } from './types';

export function editedPayload(old: AoclangPayload, code: string, input: string): AoclangPayload {
  return {
    ...old, code, input, ok: false, ran: false, diagnostics: [], lints: [],
    generatedRust: '', setupMs: null, setupOutput: null, part1: null, part2: null,
    runtimeError: null, runtimeErrorLine: null,
  };
}
