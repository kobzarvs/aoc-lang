/* tslint:disable */
/* eslint-disable */

/**
 * Pre-compiled `aoclang` program handle for running multi-case test suites without recompiling.
 */
export class CompiledProgram {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    check_json(): string;
    run_case(input_text: string, part_filter: number, max_steps: number): string;
    symbols_json(): string;
}

/**
 * Compile and type-check an `aoclang` program without executing it.
 * Note: `wasm32-unknown-unknown` compiles with `panic = "abort"`, so `catch_unwind` is host-only;
 * on WASM all compiler/evaluator errors return `Result` and unexpected VM traps are recovered by
 * Worker re-instantiation in the Playground UI.
 */
export function check_program(name: string, source: string): string;

/**
 * Multi-file VFS check + Rust codegen returning JSON (`CheckResult`).
 */
export function check_project_json(entry_name: string, source: string, files_json: string, profile?: string | null): string;

export function compile_program(name: string, source: string): CompiledProgram;

/**
 * Fast live lint + type inference (without Rust codegen) returning diagnostics and inferred symbols.
 */
export function lint_program(name: string, source: string): string;

/**
 * Multi-file VFS lint + type inference returning JSON (`LintResult`).
 */
export function lint_project_json(entry_name: string, source: string, files_json: string, profile?: string | null): string;

/**
 * Compile, generate Rust, and execute an `aoclang` program in-browser with a step limit.
 */
export function run_program(name: string, source: string, input_text: string, max_steps: number): string;

/**
 * Compile, generate Rust, and execute either `part1` (`part_filter=1`), `part2` (`part_filter=2`),
 * or both (`part_filter=0`).
 */
export function run_program_part(name: string, source: string, input_text: string, part_filter: number, max_steps: number): string;

/**
 * Multi-file VFS compile + execute returning JSON (`RunResult`).
 */
export function run_project_json(entry_name: string, source: string, files_json: string, input: string, max_steps: number, profile?: string | null): string;

/**
 * Multi-file VFS compile + execute either `part1` (`part_filter=1`), `part2` (`part_filter=2`),
 * or both / `fn main()` (`part_filter=0`) returning JSON (`RunResult`).
 */
export function run_project_part_json(entry_name: string, source: string, files_json: string, input: string, part_filter: number, max_steps: number, profile?: string | null): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_compiledprogram_free: (a: number, b: number) => void;
    readonly check_program: (a: number, b: number, c: number, d: number) => [number, number];
    readonly check_project_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number];
    readonly compile_program: (a: number, b: number, c: number, d: number) => number;
    readonly compiledprogram_check_json: (a: number) => [number, number];
    readonly compiledprogram_run_case: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly compiledprogram_symbols_json: (a: number) => [number, number];
    readonly lint_program: (a: number, b: number, c: number, d: number) => [number, number];
    readonly lint_project_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number];
    readonly run_program: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => [number, number];
    readonly run_program_part: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => [number, number];
    readonly run_project_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number) => [number, number];
    readonly run_project_part_json: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: number, l: number) => [number, number];
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
