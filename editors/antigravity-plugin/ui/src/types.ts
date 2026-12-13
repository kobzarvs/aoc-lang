export interface DiagnosticItem {
  line: number;
  col: number | null;
  end_line: number | null;
  end_col: number | null;
  message: string;
  severity: 'error' | 'warning' | 'info' | string;
  code: string | null;
  suggestion: string | null;
}

export interface PartResult {
  output: string;
  ms: number;
  interrupted?: boolean;
}

export type StudioMode = 'code' | 'studio';

export interface AoclangPayload {
  mode: StudioMode;
  title: string;
  code: string;
  input: string;
  filePath: string | null;
  ok: boolean;
  diagnostics: DiagnosticItem[];
  lints: DiagnosticItem[];
  generatedRust: string;
  setupMs: number | null;
  setupOutput: string | null;
  part1: PartResult | null;
  part2: PartResult | null;
  runtimeError: string | null;
  runtimeErrorLine: number | null;
  ran: boolean;
}

function asNullableNumber(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null;
}

function asNullableString(v: unknown): string | null {
  return typeof v === 'string' && v.length > 0 ? v : null;
}

function normalizeDiagnostic(raw: unknown, defaultSeverity: 'error' | 'warning'): DiagnosticItem | null {
  if (!raw || typeof raw !== 'object') return null;
  const r = raw as Record<string, unknown>;
  const message = typeof r.message === 'string' ? r.message : String(r.message ?? '');
  if (!message) return null;
  const line = typeof r.line === 'number' && Number.isFinite(r.line) ? r.line : 1;
  const col = asNullableNumber(r.col);
  const end_line = asNullableNumber(r.end_line ?? r.endLine);
  const end_col = asNullableNumber(r.end_col ?? r.endCol);
  const severity =
    typeof r.severity === 'string' && r.severity.length > 0 ? r.severity.toLowerCase() : defaultSeverity;
  const code = asNullableString(r.code ?? r.stage);
  const suggestion = asNullableString(r.suggestion);
  return { line, col, end_line, end_col, message, severity, code, suggestion };
}

function normalizePart(raw: unknown): PartResult | null {
  if (!raw || typeof raw !== 'object') return null;
  const r = raw as Record<string, unknown>;
  if (typeof r.output !== 'string') return null;
  return {
    output: r.output,
    ms: typeof r.ms === 'number' && Number.isFinite(r.ms) ? r.ms : 0,
    interrupted: Boolean(r.interrupted),
  };
}

export function normalizePayload(
  raw: unknown,
  fallback?: Partial<AoclangPayload>
): AoclangPayload {
  const r = (raw && typeof raw === 'object' ? raw : {}) as Record<string, unknown>;

  const diagnosticsRaw = Array.isArray(r.diagnostics) ? r.diagnostics : [];
  const lintsRaw = Array.isArray(r.lints)
    ? r.lints
    : Array.isArray(r.warnings)
      ? r.warnings
      : [];

  const diagnostics = diagnosticsRaw
    .map((d) => normalizeDiagnostic(d, 'error'))
    .filter((d): d is DiagnosticItem => d !== null);

  const lints = lintsRaw
    .map((d) => normalizeDiagnostic(d, 'warning'))
    .filter((d): d is DiagnosticItem => d !== null);

  const code = typeof r.code === 'string' ? r.code : (fallback?.code ?? '');
  const input = typeof r.input === 'string' ? r.input : (fallback?.input ?? '');
  const title =
    typeof r.title === 'string' && r.title.trim().length > 0
      ? r.title
      : (fallback?.title ?? 'aoclang Studio');
  const filePath =
    r.filePath === null || r.file_path === null
      ? null
      : typeof r.filePath === 'string'
        ? r.filePath
        : typeof r.file_path === 'string'
          ? r.file_path
          : (fallback?.filePath ?? null);

  const generatedRust =
    typeof r.generatedRust === 'string'
      ? r.generatedRust
      : typeof r.generated_rust === 'string'
        ? r.generated_rust
        : (fallback?.generatedRust ?? '');

  const setupMs = asNullableNumber(r.setupMs ?? r.setup_ms);
  const setupOutput =
    typeof r.setupOutput === 'string'
      ? r.setupOutput
      : typeof r.setup_output === 'string'
        ? r.setup_output
        : null;

  const part1 = normalizePart(r.part1);
  const part2 = normalizePart(r.part2);

  const runtimeError =
    typeof r.runtimeError === 'string'
      ? r.runtimeError
      : typeof r.runtime_error === 'string'
        ? r.runtime_error
        : null;
  const runtimeErrorLine = asNullableNumber(r.runtimeErrorLine ?? r.runtime_error_line);

  const ok = typeof r.ok === 'boolean' ? r.ok : diagnostics.length === 0 && !runtimeError;
  const ran =
    typeof r.ran === 'boolean'
      ? r.ran
      : Boolean(part1 || part2 || runtimeError || setupOutput !== null);

  const mode: StudioMode =
    r.mode === 'code' || r.mode === 'studio'
      ? r.mode
      : (fallback?.mode ?? 'studio');

  return {
    mode,
    title,
    code,
    input,
    filePath,
    ok,
    diagnostics,
    lints,
    generatedRust,
    setupMs,
    setupOutput,
    part1,
    part2,
    runtimeError,
    runtimeErrorLine,
    ran,
  };
}

export function formatMs(ms: number): string {
  if (ms < 0.01) return '< 0.01 ms';
  if (ms < 10) return `${ms.toFixed(2)} ms`;
  return `${ms.toFixed(1)} ms`;
}
