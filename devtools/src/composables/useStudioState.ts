import { normalizeDiagFilePath, normalizeModuleFilename } from '../../../shared/vfs';
import {
  computed,
  getCurrentInstance,
  onBeforeUnmount,
  onMounted,
  provide,
  ref,
  watch,
  type InjectionKey,
  type Ref,
} from 'vue';
import type {
  AlgoRecommendation,
  AnswerSubmitVerdict,
  AvailableDay,
  AvailableYear,
  CaseExecutionResult,
  CompileProfile,
  ExtractedTestOverride,
  InputShape,
  ProjectFilesMap,
  PurifiedBrief,
  RawPuzzleSnapshot,
  SubmittedAnswerRecord,
  SuiteTestCaseInput,
  TestCase,
  TranslatedBlock,
  TranslationProgress,
  WasmDiagnostic,
  WasmSymbolInfo,
} from '../core/domain/schemas';
import { getMaxDaysForYear, getMaxStarsForYear } from '../core/extractor/domExtractor';
import { copyTextToClipboard } from '../core/extractor/briefMarkdown';
import { TEMPLATE_BY_ID } from '../core/advisor/templates';
import {
  ADVISOR_KEY,
  PAGE_CLIENT_KEY,
  PURIFIER_KEY,
  TRANSLATOR_KEY,
  VAULT_KEY,
  WASM_RUNNER_KEY,
  usePort,
} from '../di/keys';

export type BriefViewMode = 'ru' | 'en';
export type StudioBottomTab = 'vis' | 'output';
export const PERSONAL_INPUT_TARGET_ID = 'personal-input';

export interface StudioVisBridge {
  inspectedTargetId: Ref<string | null>;
  activeBottomTab: Ref<StudioBottomTab>;
  visMaximized: Ref<boolean>;
  personalResult: Ref<CaseExecutionResult | null>;
  openVisualization: (targetId: string) => void;
  setActiveBottomTab: (tab: StudioBottomTab) => void;
  setVisMaximized: (maximized: boolean) => void;
}

export const STUDIO_VIS_BRIDGE_KEY: InjectionKey<StudioVisBridge> = Symbol('STUDIO_VIS_BRIDGE');

function hasVisScenes(res: CaseExecutionResult | null | undefined): boolean {
  return Boolean(res?.vis && res.vis.scenes.length > 0);
}

export interface PuzzleContext {
  readonly seq: number;
  readonly userHash: string;
  readonly year: number | null;
  readonly day: number | null;
  readonly dayKey: string;
  readonly blockName: string;
}

export { normalizeModuleFilename };

export function buildDefaultStarterCode(year: number | null, day: number | null): string {
  const yrArg = year !== null ? `${year}` : '';
  const dayComment = year && day ? `// AoC ${year} · Day ${day}` : '// Advent of Code';
  return `${dayComment}
common:
    lines = input(${yrArg}).lines()

part1:
    print(len(lines))

part2:
    pass
`;
}

function isRustValidEscape(code: string, backslashIdx: number): number {
  const next = code[backslashIdx + 1];
  if (!next) return -1;
  if (
    next === 'n' ||
    next === 'r' ||
    next === 't' ||
    next === '\\' ||
    next === '0' ||
    next === "'" ||
    next === '"'
  ) {
    return backslashIdx + 2;
  }
  if (next === 'x') {
    const hex = code.slice(backslashIdx + 2, backslashIdx + 4);
    if (!/^[0-7][0-9a-fA-F]$/.test(hex)) {
      // Rust rejects \x80..\xff in char and str literals
      return -1;
    }
    return backslashIdx + 4;
  }
  if (next === 'u' && code[backslashIdx + 2] === '{') {
    const close = code.indexOf('}', backslashIdx + 3);
    if (close < 0) return -1;
    const hex = code.slice(backslashIdx + 3, close);
    if (!/^[0-9a-fA-F_]{1,6}$/.test(hex)) return -1;
    const val = Number.parseInt(hex.replace(/_/g, ''), 16);
    if (!Number.isFinite(val) || val > 0x10ffff || (val >= 0xd800 && val <= 0xdfff)) return -1;
    return close + 1;
  }
  return -1;
}

/**
 * Checks whether `code` can be embedded directly inside `aoc! { dayXX { ... }}` without
 * violating Rust 2024 lexer rules (multi-char/empty `'...'` strings, `\x80..\xff` escapes,
 * `/*` block-comment starters, unbalanced brackets, or Rust 2024 guarded prefixes/suffixes).
 */
export function canEmbedInRustBraces(code: string): boolean {
  const stack: string[] = [];
  const n = code.length;
  let i = 0;

  while (i < n) {
    const ch = code[i]!;
    const next = i + 1 < n ? code[i + 1]! : '';

    // Line comment `// ...` (valid in both aoclang and Rust)
    if (ch === '/' && next === '/') {
      i += 2;
      while (i < n && code[i] !== '\n') i += 1;
      continue;
    }

    // `/*` starts a nested block comment in Rust but is NOT a comment in aoclang
    if (ch === '/' && next === '*') {
      return false;
    }

    // Double-quoted string literal
    if (ch === '"') {
      if (i > 0 && /[A-Za-z0-9_]/.test(code[i - 1]!)) return false;
      i += 1;
      let closed = false;
      while (i < n) {
        const sc = code[i]!;
        if (sc === '\r' || sc === '\n') return false;
        if (sc === '\\') {
          const after = isRustValidEscape(code, i);
          if (after < 0) return false;
          i = after;
          continue;
        }
        if (sc === '"') {
          i += 1;
          closed = true;
          break;
        }
        i += 1;
      }
      if (!closed) return false;
      if (i < n && /[A-Za-z_]/.test(code[i]!)) return false;
      continue;
    }

    // Single-quoted literal: valid in Rust ONLY if it is a single Unicode scalar char literal
    if (ch === "'") {
      if (i > 0 && /[A-Za-z0-9_]/.test(code[i - 1]!)) return false;
      i += 1;
      if (i >= n) return false;
      if (code[i] === "'" || code[i] === '\n' || code[i] === '\r') return false;
      if (code[i] === '\\') {
        const after = isRustValidEscape(code, i);
        if (after < 0) return false;
        i = after;
      } else {
        const cp = code.codePointAt(i);
        if (cp === undefined) return false;
        i += cp > 0xffff ? 2 : 1;
      }
      if (i >= n || code[i] !== "'") return false;
      i += 1;
      if (i < n && /[A-Za-z_]/.test(code[i]!)) return false;
      continue;
    }

    // Bracket balance check
    if (ch === '(') {
      stack.push(')');
      i += 1;
      continue;
    }
    if (ch === '[') {
      stack.push(']');
      i += 1;
      continue;
    }
    if (ch === '{') {
      stack.push('}');
      i += 1;
      continue;
    }
    if (ch === ')' || ch === ']' || ch === '}') {
      if (stack.length === 0 || stack.pop() !== ch) return false;
      i += 1;
      continue;
    }

    // Backtick and stray backslash outside strings are invalid Rust tokens
    if (ch === '`' || ch === '\\') {
      return false;
    }

    // `#` immediately after identifier or number triggers Rust 2024 guarded prefix / raw ident
    if (ch === '#') {
      if (i > 0 && /[A-Za-z0-9_]/.test(code[i - 1]!)) return false;
      i += 1;
      continue;
    }

    // Numbers: allow standard Rust decimal/underscore/scientific floats, reject unknown alpha suffixes
    if (ch >= '0' && ch <= '9') {
      while (i < n && /[0-9_]/.test(code[i]!)) i += 1;
      if (i < n && code[i] === '.' && i + 1 < n && code[i + 1]! >= '0' && code[i + 1]! <= '9') {
        i += 1;
        while (i < n && /[0-9_]/.test(code[i]!)) i += 1;
      }
      if (i < n && (code[i] === 'e' || code[i] === 'E')) {
        let j = i + 1;
        if (j < n && (code[j] === '+' || code[j] === '-')) j += 1;
        if (j < n && code[j]! >= '0' && code[j]! <= '9') {
          i = j;
          while (i < n && /[0-9_]/.test(code[i]!)) i += 1;
        } else {
          return false;
        }
      }
      if (i < n && (/[A-Za-z_]/.test(code[i]!) || code[i] === '"' || code[i] === "'" || code[i] === '#')) {
        return false;
      }
      continue;
    }

    // Identifiers: reject immediately touching `"`, `'`, or `#` (Rust 2024 reserved prefixes)
    if (/[A-Za-z_]/.test(ch)) {
      while (i < n && /[A-Za-z0-9_]/.test(code[i]!)) i += 1;
      if (i < n && (code[i] === '"' || code[i] === "'" || code[i] === '#')) {
        return false;
      }
      continue;
    }

    // Whitespace and standard ASCII punctuation
    const codeUnit = ch.charCodeAt(0);
    if (codeUnit > 0x7f) {
      return false;
    }
    i += 1;
  }

  return stack.length === 0;
}

export function formatRustDayFile(blockName: string, rawCode: string, profile: CompileProfile = 'aoc'): string {
  const macro = profile === 'core' ? 'program' : 'aoc';
  const trimmed = rawCode.trim();
  if (/^\s*(?:use\s+aoclang::(?:aoc|program);|(?:aoc|program)!\s*\{)/.test(trimmed)) {
    return `${trimmed}\n`;
  }
  const safeBlockName = /^[A-Za-z_][A-Za-z0-9_]*$/.test(blockName) ? blockName : 'playground';
  const normalized = trimmed.replace(/\r\n?/g, '\n');
  const indented = normalized
    .split('\n')
    .map((line) => (line.trim().length > 0 ? `    ${line}` : ''))
    .join('\n');

  if (canEmbedInRustBraces(normalized)) {
    return `use aoclang::${macro};\n\n${macro}! { ${safeBlockName} {\n${indented}\n}}\n`;
  }

  let hashes = 1;
  for (const m of indented.matchAll(/"(#*)/g)) {
    const needed = (m[1]?.length ?? 0) + 1;
    if (needed > hashes) hashes = needed;
  }
  const fence = '#'.repeat(hashes);
  return `use aoclang::${macro};\n\n${macro}! { ${safeBlockName} r${fence}"\n${indented}\n"${fence} }\n`;
}

function hashText(s: string): string {
  let h = 2166136261;
  for (let i = 0; i < s.length; i += 1) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0).toString(36);
}

function formatError(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export const DEFAULT_SPLIT_RATIOS: [number, number, number] = [32, 40, 28];
export const DEFAULT_LEFT_SIDEBAR_SPLIT_PCT = 56;
export const MIN_LEFT_SIDEBAR_SPLIT_PCT = 20;
export const MAX_LEFT_SIDEBAR_SPLIT_PCT = 80;
export const DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT = 38;
export const MIN_EXAMPLE_OUTPUT_SPLIT_PCT = 18;
export const MAX_EXAMPLE_OUTPUT_SPLIT_PCT = 78;
const PERSONAL_CASE_TIMEOUT_MS = 180_000;

function clampLeftSidebarSplitPct(pct: number): number {
  if (!Number.isFinite(pct)) return DEFAULT_LEFT_SIDEBAR_SPLIT_PCT;
  return Math.max(
    MIN_LEFT_SIDEBAR_SPLIT_PCT,
    Math.min(MAX_LEFT_SIDEBAR_SPLIT_PCT, Number(pct.toFixed(2))),
  );
}

function clampExampleOutputSplitPct(pct: number): number {
  if (!Number.isFinite(pct)) return DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT;
  return Math.max(
    MIN_EXAMPLE_OUTPUT_SPLIT_PCT,
    Math.min(MAX_EXAMPLE_OUTPUT_SPLIT_PCT, Number(pct.toFixed(2))),
  );
}

function normalizeSplitRatios(raw: unknown): [number, number, number] {
  if (!Array.isArray(raw) || raw.length !== 3) return [...DEFAULT_SPLIT_RATIOS];
  const nums = raw.map((v) => Number(v));
  if (nums.some((n) => !Number.isFinite(n) || n < 18 || n > 64)) {
    return [...DEFAULT_SPLIT_RATIOS];
  }
  const sum = nums[0]! + nums[1]! + nums[2]!;
  if (Math.abs(sum - 100) > 1) return [...DEFAULT_SPLIT_RATIOS];
  return [
    Number(nums[0]!.toFixed(2)),
    Number(nums[1]!.toFixed(2)),
    Number(nums[2]!.toFixed(2)),
  ];
}

/**
 * Recovers stored array values even if `chrome.storage.local.set` previously serialized
 * a Vue 3 reactive `Proxy(Array)` into a numeric-keyed plain object `{"0": ..., "1": ...}`.
 */
export function normalizeStoredArray<T>(raw: unknown): T[] {
  if (Array.isArray(raw)) return raw as T[];
  if (raw && typeof raw === 'object') {
    return Object.entries(raw as Record<string, unknown>)
      .filter(([k]) => /^\d+$/.test(k))
      .sort((a, b) => Number(a[0]) - Number(b[0]))
      .map(([, v]) => v as T);
  }
  return [];
}

export function useStudioState() {
  const purifier = usePort(PURIFIER_KEY);
  const translator = usePort(TRANSLATOR_KEY);
  const advisor = usePort(ADVISOR_KEY);
  const wasmRunner = usePort(WASM_RUNNER_KEY);
  const pageClient = usePort(PAGE_CLIENT_KEY);
  const vault = usePort(VAULT_KEY);

  // Page & Brief state
  const snapshot = ref<RawPuzzleSnapshot | null>(null);
  const availableYears = ref<AvailableYear[]>([]);
  const availableYearsLoading = ref(false);
  const navigatingToYear = ref<number | null>(null);
  const availableDays = ref<AvailableDay[]>([]);
  const availableDaysYear = ref<number | null>(null);
  const availableDaysLoading = ref(false);
  const navigatingToDay = ref<number | null>(null);
  const leftSectionsOpen = ref<{ brief: boolean; advisor: boolean }>({
    brief: true,
    advisor: true,
  });
  const splitRatios = ref<[number, number, number]>([...DEFAULT_SPLIT_RATIOS]);
  const brief = ref<PurifiedBrief | null>(null);
  const briefViewMode = ref<BriefViewMode>('ru');
  const translationProgress = ref<TranslationProgress>({
    availability: 'fallback',
    downloadPercent: null,
    engineLabel: 'Проверка переводчика…',
  });
  const translatedBlocks = ref<Record<string, TranslatedBlock>>({});
  const translating = ref(false);
  const pageError = ref<string | null>(null);
  const saveError = ref<string | null>(null);

  // Advisor state
  const inputShape = ref<InputShape | null>(null);
  const recommendations = ref<AlgoRecommendation[]>([]);

  // Test cases & Personal Input
  const baseExtractedTests = ref<TestCase[]>([]);
  const extractedOverrides = ref<Record<string, ExtractedTestOverride>>({});
  const extractedTests = ref<TestCase[]>([]);
  const customTests = ref<TestCase[]>([]);
  const personalInput = ref<string | null>(null);
  const personalInputLoading = ref(false);
  const personalInputError = ref<string | null>(null);
  const submittedAnswers = ref<{
    part1: SubmittedAnswerRecord[];
    part2: SubmittedAnswerRecord[];
  }>({ part1: [], part2: [] });
  const submittingPart = ref<1 | 2 | null>(null);
  const lastSubmitNotice = ref<{
    part: 1 | 2;
    verdict: AnswerSubmitVerdict;
    text: string;
  } | null>(null);

  // Playground & WASM state
  const code = ref<string>('');
  const profile = ref<CompileProfile>('aoc');
  const projectFiles = ref<ProjectFilesMap>({});
  const activeFile = ref<string | null>(null);
  const generatedRust = ref<string>('');
  const diagnostics = ref<WasmDiagnostic[]>([]);
  const warnings = ref<WasmDiagnostic[]>([]);
  const liveSymbols = ref<WasmSymbolInfo[]>([]);
  const lintOk = ref(true);
  const isRunning = ref(false);
  const wasmReady = ref(false);
  const wasmBootError = ref<string | null>(null);
  const runResults = ref<Record<string, CaseExecutionResult>>({});
  const personalResult = ref<CaseExecutionResult | null>(null);
  const activeRunningCaseId = ref<string | null>(null);
  const inspectedTargetId = ref<string | null>(null);
  const inspectedCaseId = computed<string | null>({
    get: () => inspectedTargetId.value,
    set: (val) => {
      inspectedTargetId.value = val;
    },
  });
  const activeBottomTab = ref<StudioBottomTab>('output');
  const visMaximized = ref(false);
  const exampleOutputCollapsed = ref(false);
  const leftSidebarSplitPct = ref(DEFAULT_LEFT_SIDEBAR_SPLIT_PCT);
  const exampleOutputSplitPct = ref(DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT);
  const toastMessage = ref<string | null>(null);

  let lintTimer: number | undefined;
  let saveTimer: number | undefined;
  const dirtyFilesByDay = new Map<string, { files: ProjectFilesMap; rev: number }>();
  const dirtyProfileByDay = new Map<string, { profile: CompileProfile; rev: number }>();
  const writes = new Map<string, Promise<boolean>>();
  let toastTimer: number | undefined;
  let navResetTimer: number | undefined;
  let snapshotSeq = 0;
  let translateSeq = 0;
  let switchingDepth = 0;
  let lintSeq = 0;
  let checkSeq = 0;
  let runSeq = 0;
  let submitSeq = 0;
  let codeRev = 0;
  let suppressCodeWatch = false;
  let deferredLintAfterRun = false;
  let pendingNavAction:
    | { kind: 'year'; year: number }
    | { kind: 'day'; day: number }
    | null = null;
  const dirtyCodeByDay = new Map<string, { code: string; rev: number }>();
  let unsubscribeSnapshot: (() => void) | null = null;

  const dayKey = computed(() => {
    const s = snapshot.value;
    if (!s || s.year === null || s.day === null) return 'scratch';
    return `${s.year}-${String(s.day).padStart(2, '0')}`;
  });

  const blockName = computed(() => {
    const s = snapshot.value;
    if (!s || s.day === null) return 'playground';
    return `day${String(s.day).padStart(2, '0')}`;
  });

  const modifiedExtractedIds = computed<Record<string, boolean>>(() => {
    const map: Record<string, boolean> = {};
    for (const id of Object.keys(extractedOverrides.value)) {
      map[id] = true;
    }
    return map;
  });

  const allTestCases = computed<TestCase[]>(() => [
    ...extractedTests.value,
    ...customTests.value,
  ]);

  const inspectedTestCase = computed<TestCase | null>(() => {
    const id = inspectedTargetId.value;
    if (!id) return null;
    if (id === PERSONAL_INPUT_TARGET_ID) {
      const part: 1 | 2 = snapshot.value?.activeSubmitLevel === 2 ? 2 : 1;
      return {
        id: PERSONAL_INPUT_TARGET_ID,
        part,
        label: '⚡ Мой input.txt',
        input: personalInput.value ?? '',
        expectedAnswer:
          (part === 2
            ? snapshot.value?.solvedAnswers.part2
            : snapshot.value?.solvedAnswers.part1) ?? '',
        confidence: 'custom',
        source: 'custom',
        contextSnippet: 'Личный ввод Advent of Code',
      };
    }
    return allTestCases.value.find((tc) => tc.id === id) ?? null;
  });

  const inspectedCaseResult = computed<CaseExecutionResult | null>(() => {
    const id = inspectedTargetId.value;
    if (!id) return null;
    if (id === PERSONAL_INPUT_TARGET_ID) {
      return personalResult.value;
    }
    return runResults.value[id] ?? null;
  });

  const testSummary = computed(() => {
    const cases = allTestCases.value;
    let passed = 0;
    let failed = 0;
    for (const tc of cases) {
      const r = runResults.value[tc.id];
      if (!r) continue;
      if (r.status === 'pass') passed += 1;
      else if (r.status === 'fail' || r.status === 'error') failed += 1;
    }
    return { total: cases.length, passed, failed };
  });

  function captureContext(): PuzzleContext | null {
    const s = snapshot.value;
    if (!s) return null;
    return {
      seq: snapshotSeq,
      userHash: s.userHash,
      year: s.year,
      day: s.day,
      dayKey:
        s.year !== null && s.day !== null
          ? `${s.year}-${String(s.day).padStart(2, '0')}`
          : 'scratch',
      blockName: s.day !== null ? `day${String(s.day).padStart(2, '0')}` : 'playground',
    };
  }

  function isActiveContext(ctx: PuzzleContext): boolean {
    const s = snapshot.value;
    return (
      ctx.seq === snapshotSeq &&
      s !== null &&
      s.userHash === ctx.userHash &&
      s.year === ctx.year &&
      s.day === ctx.day
    );
  }

  function showToast(msg: string): void {
    toastMessage.value = msg;
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      toastMessage.value = null;
    }, 2800);
  }

  // One writer per puzzle. Edits replace only the pending successor of an in-flight write.
  function saveDay(key: string): Promise<boolean> {
    const running = writes.get(key);
    if (running) return running;
    const task = Promise.resolve().then(async () => {
      try {
        while (dirtyFilesByDay.has(key) || dirtyCodeByDay.has(key) || dirtyProfileByDay.has(key)) {
          const modules = dirtyFilesByDay.get(key);
          if (modules) {
            await vault.setRecord('projectFiles', key, modules.files);
            if (dirtyFilesByDay.get(key)?.rev === modules.rev) dirtyFilesByDay.delete(key);
          }
          const main = dirtyCodeByDay.get(key);
          if (main) {
            await vault.setRecord('code', key, main.code);
            if (dirtyCodeByDay.get(key)?.rev === main.rev) dirtyCodeByDay.delete(key);
          }
          const prof = dirtyProfileByDay.get(key);
          if (prof) {
            await vault.setRecord('profile', key, prof.profile);
            if (dirtyProfileByDay.get(key)?.rev === prof.rev) dirtyProfileByDay.delete(key);
          }
        }
        if (!dirtyFilesByDay.size && !dirtyCodeByDay.size && !dirtyProfileByDay.size) {
          saveError.value = null;
        }
        return true;
      } catch (err) {
        saveError.value = `Не удалось сохранить решение ${key}: ${formatError(err)}`;
        showToast(saveError.value);
        return false;
      } finally {
        writes.delete(key);
      }
    });
    writes.set(key, task);
    return task;
  }

  async function flushPendingCodeSave(opts?: { throwOnError?: boolean }): Promise<boolean> {
    window.clearTimeout(saveTimer);
    const keys = new Set([
      ...dirtyCodeByDay.keys(),
      ...dirtyFilesByDay.keys(),
      ...dirtyProfileByDay.keys(),
      ...writes.keys(),
    ]);
    const results = await Promise.all([...keys].map(saveDay));
    const ok = results.every(Boolean);
    if (!ok && opts?.throwOnError) throw new Error(saveError.value ?? 'Ошибка сохранения');
    return ok;
  }

  async function retryCodeSave(): Promise<boolean> {
    const ok = await flushPendingCodeSave();
    if (ok) {
      pendingNavAction = null;
      showToast('Решение сохранено');
    }
    return ok;
  }

  async function discardUnsavedAndContinue(): Promise<void> {
    window.clearTimeout(saveTimer);
    dirtyCodeByDay.clear();
    dirtyFilesByDay.clear();
    dirtyProfileByDay.clear();
    saveError.value = null;
    const pending = pendingNavAction;
    pendingNavAction = null;
    if (pending?.kind === 'year') {
      await selectYear(pending.year);
      return;
    }
    if (pending?.kind === 'day') {
      await selectDay(pending.day);
      return;
    }
    showToast('Несохранённые изменения сброшены из очереди записи');
  }

  function rebuildExtractedTestsWithOverrides(): void {
    const overrides = extractedOverrides.value;
    extractedTests.value = baseExtractedTests.value.map((base) => {
      const ov = overrides[base.id];
      return ov ? { ...base, ...ov } : { ...base };
    });
  }

  function mergeAvailableDays(
    year: number,
    baseDays: AvailableDay[],
    snap: RawPuzzleSnapshot,
    savedTitles: Record<string, string>,
  ): AvailableDay[] {
    const byDay = new Map<number, AvailableDay>();
    for (const item of baseDays) {
      byDay.set(item.day, { ...item });
    }

    if (snap.year === year && snap.isPuzzlePage && snap.day !== null) {
      const prev = byDay.get(snap.day);
      byDay.set(snap.day, {
        day: snap.day,
        stars: snap.stars,
        title: snap.title || prev?.title,
      });
    }

    for (const entry of byDay.values()) {
      const titleKey = `${year}-${String(entry.day).padStart(2, '0')}`;
      if (!entry.title && savedTitles[titleKey]) {
        entry.title = savedTitles[titleKey];
      }
    }

    return Array.from(byDay.values()).sort((a, b) => a.day - b.day);
  }

  async function loadSavedTitlesForYear(
    year: number,
    days: AvailableDay[],
  ): Promise<Record<string, string>> {
    const map: Record<string, string> = {};
    const maxDays = getMaxDaysForYear(year);
    const dayNums = new Set<number>();
    for (const d of days) dayNums.add(d.day);
    if (dayNums.size === 0) {
      for (let d = 1; d <= maxDays; d += 1) dayNums.add(d);
    }
    await Promise.all(
      Array.from(dayNums).map(async (d) => {
        const titleKey = `${year}-${String(d).padStart(2, '0')}`;
        try {
          const t = await vault.getRecord('dayTitle', titleKey);
          if (t) map[titleKey] = t;
        } catch {
          // Ignore individual storage read errors
        }
      }),
    );
    return map;
  }

  async function loadAvailableYears(
    snap: RawPuzzleSnapshot,
    seq: number,
    forceRefresh = false,
  ): Promise<void> {
    availableYearsLoading.value = true;
    try {
      const fetched = await pageClient.getAvailableYears({ forceRefresh });
      if (seq !== snapshotSeq) return;
      const byYear = new Map<number, AvailableYear>();
      for (const item of fetched) {
        byYear.set(item.year, { ...item });
      }
      if (snap.year !== null && !byYear.has(snap.year)) {
        byYear.set(snap.year, {
          year: snap.year,
          maxDays: getMaxDaysForYear(snap.year),
          maxStars: getMaxStarsForYear(snap.year),
          stars: null,
        });
      }
      availableYears.value = Array.from(byYear.values()).sort((a, b) => b.year - a.year);
    } catch {
      if (seq !== snapshotSeq) return;
      if (snap.year !== null && !availableYears.value.some((y) => y.year === snap.year)) {
        availableYears.value = [
          ...availableYears.value,
          {
            year: snap.year,
            maxDays: getMaxDaysForYear(snap.year),
            maxStars: getMaxStarsForYear(snap.year),
            stars: null,
          },
        ].sort((a, b) => b.year - a.year);
      }
    } finally {
      if (seq === snapshotSeq) {
        availableYearsLoading.value = false;
      }
    }
  }

  async function loadAvailableDays(
    snap: RawPuzzleSnapshot,
    seq: number,
    forceRefresh = false,
  ): Promise<void> {
    if (snap.year === null) {
      availableDays.value = [];
      availableDaysYear.value = null;
      availableDaysLoading.value = false;
      return;
    }

    const year = snap.year;

    if (snap.isPuzzlePage && snap.day !== null && snap.title) {
      const titleKey = `${year}-${String(snap.day).padStart(2, '0')}`;
      try {
        const existingTitle = await vault.getRecord('dayTitle', titleKey);
        if (seq !== snapshotSeq) return;
        if (existingTitle !== snap.title) {
          await vault.setRecord('dayTitle', titleKey, snap.title);
          if (seq !== snapshotSeq) return;
        }
      } catch {
        // Non-fatal: day title caching must not abort calendar loading
      }
    }

    if (snap.isCalendarPage && snap.calendarDays) {
      const savedTitles = await loadSavedTitlesForYear(year, snap.calendarDays);
      if (seq !== snapshotSeq) return;
      availableDays.value = mergeAvailableDays(year, snap.calendarDays, snap, savedTitles);
      availableDaysYear.value = year;
      availableDaysLoading.value = false;
      return;
    }

    if (availableDaysYear.value !== year) {
      availableDays.value =
        snap.isPuzzlePage && snap.day !== null
          ? [{ day: snap.day, stars: snap.stars, title: snap.title || undefined }]
          : [];
      availableDaysYear.value = year;
    } else if (snap.isPuzzlePage && snap.day !== null) {
      const savedTitles = await loadSavedTitlesForYear(year, availableDays.value);
      if (seq !== snapshotSeq) return;
      availableDays.value = mergeAvailableDays(year, availableDays.value, snap, savedTitles);
    }

    availableDaysLoading.value = true;
    try {
      const fetched = await pageClient.getAvailableDays(year, { forceRefresh });
      if (seq !== snapshotSeq) return;
      const savedTitles = await loadSavedTitlesForYear(year, fetched);
      if (seq !== snapshotSeq) return;
      availableDays.value = mergeAvailableDays(year, fetched, snap, savedTitles);
      availableDaysYear.value = year;
    } catch {
      if (seq !== snapshotSeq) return;
      const savedTitles = await loadSavedTitlesForYear(year, availableDays.value);
      if (seq !== snapshotSeq) return;
      availableDays.value = mergeAvailableDays(year, availableDays.value, snap, savedTitles);
    } finally {
      if (seq === snapshotSeq) {
        availableDaysLoading.value = false;
      }
    }
  }

  async function translateCurrentBrief(ctx?: PuzzleContext): Promise<void> {
    const activeCtx = ctx ?? captureContext();
    const b = brief.value;
    if (!b || !activeCtx) return;

    const myTranslateSeq = ++translateSeq;
    const isStillTranslating = () =>
      myTranslateSeq === translateSeq && isActiveContext(activeCtx);

    translating.value = true;
    try {
      const nextMap: Record<string, TranslatedBlock> = {};
      for (const part of b.parts) {
        for (const item of part.items) {
          if (item.kind !== 'block') continue;
          const blk = item.block;
          const cacheKey = `brief:ru:v3:${activeCtx.year ?? 0}:${activeCtx.day ?? 0}:${part.part}:${blk.id}:${hashText(blk.html)}`;
          const translated = await translator.translateBlock(blk, cacheKey, {
            deferCacheWrite: true,
          });
          if (!isStillTranslating()) return;
          nextMap[blk.id] = translated;
        }
      }
      if (isStillTranslating()) {
        translatedBlocks.value = nextMap;
      }
    } catch {
      if (isStillTranslating()) {
        showToast('Не удалось перевести условие — используется исходный текст');
      }
    } finally {
      await translator.flushCache?.().catch(() => undefined);
      if (isStillTranslating()) {
        translating.value = false;
      }
    }
  }

  async function activateBuiltInTranslator(): Promise<void> {
    const ctx = captureContext();
    try {
      translationProgress.value = await translator.ensureReady((p) => {
        translationProgress.value = p;
      });
      if (ctx && isActiveContext(ctx)) {
        await translateCurrentBrief(ctx);
      }
    } catch {
      if (!ctx || isActiveContext(ctx)) {
        translationProgress.value = {
          availability: 'fallback',
          downloadPercent: null,
          engineLabel: 'Офлайн-глоссарий (EN + RU)',
        };
        showToast('Не удалось запустить локальный переводчик Chrome');
      }
    }
  }

  async function applySnapshot(snap: RawPuzzleSnapshot, forceRefreshDays = false): Promise<void> {
    const seq = ++snapshotSeq;
    // Cancel any in-flight execution, lint, check, translation, or submission belonging to the previous puzzle
    ++translateSeq;
    ++lintSeq;
    ++checkSeq;
    ++submitSeq;
    deferredLintAfterRun = false;
    if (isRunning.value) {
      ++runSeq;
      wasmRunner.kill();
      isRunning.value = false;
      activeRunningCaseId.value = null;
    } else {
      ++runSeq;
    }

    switchingDepth += 1;
    try {
      await flushPendingCodeSave();
      if (seq !== snapshotSeq) return;
      const key =
        snap.year !== null && snap.day !== null
          ? `${snap.year}-${String(snap.day).padStart(2, '0')}`
          : 'scratch';

      const hasDay = snap.year !== null && snap.day !== null;
      const personalKey = hasDay ? `${snap.userHash}:${snap.year}:${snap.day}` : null;
      const p1Key = hasDay ? `${snap.userHash}:${snap.year}:${snap.day}:p1` : null;
      const p2Key = hasDay ? `${snap.userHash}:${snap.year}:${snap.day}:p2` : null;

      const [
        savedCode,
        savedProfile,
        savedFiles,
        savedOverrides,
        savedCustom,
        cachedPersonal,
        p1Saved,
        p2Saved,
      ] = await Promise.all([
        vault.getRecord('code', key).catch(() => undefined),
        vault.getRecord('profile', key).catch(() => undefined),
        vault.getRecord('projectFiles', key).catch(() => undefined),
        vault.getRecord('extractedOverrides', key).catch(() => undefined),
        vault.getRecord('customTests', key).catch(() => undefined),
        personalKey ? vault.getRecord('personalInput', personalKey).catch(() => undefined) : Promise.resolve(undefined),
        p1Key ? vault.getRecord('submittedAnswers', p1Key).catch(() => undefined) : Promise.resolve(undefined),
        p2Key ? vault.getRecord('submittedAnswers', p2Key).catch(() => undefined) : Promise.resolve(undefined),
      ]);
      if (seq !== snapshotSeq) return;

      // Commit the new puzzle snapshot and all day-scoped state atomically with zero awaits in between.
      const sameDay = snapshot.value && dayKey.value === key;
      const main = dirtyCodeByDay.get(key)?.code ?? (sameDay ? code.value : savedCode);
      const modules = dirtyFilesByDay.get(key)?.files ?? (sameDay ? projectFiles.value : savedFiles);
      const dirtyProf = dirtyProfileByDay.get(key);
      window.clearTimeout(navResetTimer);
      navigatingToDay.value = null;
      navigatingToYear.value = null;

      snapshot.value = snap;
      pageError.value = null;
      liveSymbols.value = [];
      diagnostics.value = [];
      warnings.value = [];
      runResults.value = {};
      inspectedTargetId.value = null;
      activeBottomTab.value = 'output';
      visMaximized.value = false;
      exampleOutputCollapsed.value = false;
      personalResult.value = null;
      personalInput.value = cachedPersonal ? cachedPersonal : null;
      personalInputLoading.value = false;
      personalInputError.value = null;
      submittingPart.value = null;
      lastSubmitNotice.value = null;
      translatedBlocks.value = {};
      translating.value = false;

      const purified = purifier.purify(snap);
      brief.value = purified;
      baseExtractedTests.value = purified.testCases.map((tc) => ({ ...tc }));
      extractedOverrides.value =
        savedOverrides && typeof savedOverrides === 'object' ? { ...savedOverrides } : {};
      rebuildExtractedTestsWithOverrides();
      customTests.value = normalizeStoredArray<TestCase>(savedCustom).map((tc) => ({ ...tc }));
      submittedAnswers.value = hasDay
        ? {
            part1: normalizeStoredArray<SubmittedAnswerRecord>(p1Saved),
            part2: normalizeStoredArray<SubmittedAnswerRecord>(p2Saved),
          }
        : { part1: [], part2: [] };

      suppressCodeWatch = true;
      code.value = main ?? buildDefaultStarterCode(snap.year, snap.day);
      suppressCodeWatch = false;
      activeFile.value = null;
      generatedRust.value = '';
      if (dirtyProf) {
        profile.value = dirtyProf.profile;
      } else if (!sameDay) {
        profile.value = savedProfile === 'core' ? 'core' : 'aoc';
      }
      projectFiles.value = { ...modules };

      // Compute InputShape & Top-3 Algorithm Recommendations
      const shapeSource = personalInput.value ?? purified.primaryExampleInput ?? '';
      const shapeKind: 'example' | 'personal' = personalInput.value ? 'personal' : 'example';
      const shape = shapeSource ? advisor.computeInputShape(shapeSource, shapeKind) : null;
      inputShape.value = shape;
      recommendations.value = advisor.recommend(snap, purified, shape ?? undefined);

      const activeCtx = captureContext();
      // Kick off lint + translation + available years/days in parallel
      void triggerLintNow();
      if (activeCtx) {
        const startedTranslateSeq = translateSeq;
        void translateCurrentBrief(activeCtx).catch(() => {
          if (translateSeq === startedTranslateSeq && isActiveContext(activeCtx)) {
            translating.value = false;
          }
        });
      }
      void loadAvailableYears(snap, seq, forceRefreshDays);
      void loadAvailableDays(snap, seq, forceRefreshDays);
    } finally {
      switchingDepth -= 1;
    }
  }

  async function refreshSnapshot(forceRefreshDays = true): Promise<void> {
    const startSeq = snapshotSeq;
    try {
      const snap = await pageClient.getSnapshot();
      if (startSeq !== snapshotSeq) return;
      await applySnapshot(snap, forceRefreshDays);
    } catch (err) {
      if (startSeq !== snapshotSeq) return;
      pageError.value =
        err instanceof Error ? err.message : 'Не удалось прочитать страницу Advent of Code';
    }
  }

  async function selectYear(year: number): Promise<void> {
    const s = snapshot.value;
    if (s?.year === year) return;

    pendingNavAction = { kind: 'year', year };
    try {
      await flushPendingCodeSave({ throwOnError: true });
      pendingNavAction = null;
    } catch {
      return;
    }

    if (isRunning.value) {
      ++runSeq;
      wasmRunner.kill();
      isRunning.value = false;
      activeRunningCaseId.value = null;
      deferredLintAfterRun = false;
    }

    navigatingToYear.value = year;
    navigatingToDay.value = null;
    pageError.value = null;
    window.clearTimeout(navResetTimer);
    navResetTimer = window.setTimeout(() => {
      if (navigatingToYear.value === year) {
        navigatingToYear.value = null;
      }
    }, 8000);

    try {
      await pageClient.navigateToYear(year);
    } catch (err) {
      window.clearTimeout(navResetTimer);
      navigatingToYear.value = null;
      const msg =
        err instanceof Error ? err.message : 'Не удалось переключить год Advent of Code';
      pageError.value = msg;
      showToast(msg);
    }
  }

  async function selectDay(day: number): Promise<void> {
    const s = snapshot.value;
    if (!s || s.year === null) return;
    if (s.isPuzzlePage && s.day === day) return;

    pendingNavAction = { kind: 'day', day };
    try {
      await flushPendingCodeSave({ throwOnError: true });
      pendingNavAction = null;
    } catch {
      return;
    }

    if (isRunning.value) {
      ++runSeq;
      wasmRunner.kill();
      isRunning.value = false;
      activeRunningCaseId.value = null;
      deferredLintAfterRun = false;
    }

    navigatingToDay.value = day;
    pageError.value = null;
    window.clearTimeout(navResetTimer);
    navResetTimer = window.setTimeout(() => {
      if (navigatingToDay.value === day) {
        navigatingToDay.value = null;
      }
    }, 8000);

    try {
      await pageClient.navigateToDay(s.year, day);
    } catch (err) {
      window.clearTimeout(navResetTimer);
      navigatingToDay.value = null;
      const msg =
        err instanceof Error ? err.message : 'Не удалось переключить день Advent of Code';
      pageError.value = msg;
      showToast(msg);
    }
  }

  function currentProjectOptions(): { profile: CompileProfile; files: ProjectFilesMap } | undefined {
    const hasFiles = Object.keys(projectFiles.value).length > 0;
    if (profile.value === 'aoc' && !hasFiles) return undefined;
    return {
      profile: profile.value,
      files: { ...projectFiles.value },
    };
  }

  function scheduleLint(): void {
    window.clearTimeout(lintTimer);
    lintTimer = window.setTimeout(() => {
      void triggerLintNow();
    }, 120);
  }

  function persistProjectFiles(): void {
    const key = dayKey.value;
    dirtyFilesByDay.set(key, { files: { ...projectFiles.value }, rev: ++codeRev });
    void saveDay(key);
  }

  function setProfile(next: CompileProfile): void {
    if (profile.value === next) return;
    profile.value = next;
    const targetKey = dayKey.value;
    dirtyProfileByDay.set(targetKey, { profile: next, rev: ++codeRev });
    void saveDay(targetKey);
    void triggerLintNow();
  }

  function setActiveFile(name: string | null): void {
    if (name !== null && !(name in projectFiles.value)) {
      activeFile.value = null;
      return;
    }
    activeFile.value = name;
  }

  function addProjectFile(rawName: string, initialContent?: string): string | null {
    const normalized = normalizeModuleFilename(rawName, blockName.value);
    if (!normalized) {
      showToast('Некорректное имя модуля (пример: helper.aoc)');
      return null;
    }
    const existing = Object.keys(projectFiles.value).find(name =>
      normalizeDiagFilePath(name) === normalized);
    if (existing) {
      activeFile.value = existing;
      return existing;
    }
    const starter =
      initialContent ?? `// Модуль ${normalized}\npub fn helper(x: int) -> int:\n    return x + 1\n`;
    projectFiles.value = { ...projectFiles.value, [normalized]: starter };
    activeFile.value = normalized;
    persistProjectFiles();
    scheduleLint();
    return normalized;
  }

  function updateProjectFile(name: string, nextContent: string): void {
    if (!(name in projectFiles.value)) return;
    projectFiles.value = { ...projectFiles.value, [name]: nextContent };
    persistProjectFiles();
    scheduleLint();
  }

  function removeProjectFile(name: string): void {
    if (!(name in projectFiles.value)) return;
    const next = { ...projectFiles.value };
    delete next[name];
    projectFiles.value = next;
    if (activeFile.value === name) {
      activeFile.value = null;
    }
    persistProjectFiles();
    scheduleLint();
  }

  async function triggerLintNow(): Promise<void> {
    if (!wasmReady.value) return;
    // Н-01: do not queue LINT behind an active RUN_SUITE in the single-threaded WASM worker
    if (isRunning.value) {
      deferredLintAfterRun = true;
      return;
    }
    const ctx = captureContext();
    const myLintSeq = ++lintSeq;
    const capturedBlock = ctx?.blockName ?? blockName.value;
    const capturedCode = code.value;
    const projectOpts = currentProjectOptions();
    try {
      const res = projectOpts
        ? await wasmRunner.lint(capturedBlock, capturedCode, projectOpts)
        : await wasmRunner.lint(capturedBlock, capturedCode);
      if (myLintSeq !== lintSeq || (ctx && !isActiveContext(ctx))) return;
      lintOk.value = res.ok;
      diagnostics.value = res.diagnostics;
      warnings.value = res.warnings ?? [];
      if (res.ok || res.symbols.length > 0) {
        liveSymbols.value = res.symbols;
      }
    } catch {
      // Ignore superseded/cancelled lint
    }
  }

  async function refreshGeneratedRust(): Promise<void> {
    if (!wasmReady.value) return;
    const ctx = captureContext();
    const myCheckSeq = ++checkSeq;
    const capturedBlock = ctx?.blockName ?? blockName.value;
    const capturedCode = code.value;
    const projectOpts = currentProjectOptions();
    try {
      const res = projectOpts
        ? await wasmRunner.check(capturedBlock, capturedCode, projectOpts)
        : await wasmRunner.check(capturedBlock, capturedCode);
      if (myCheckSeq !== checkSeq || (ctx && !isActiveContext(ctx))) return;
      lintOk.value = res.ok;
      diagnostics.value = res.diagnostics;
      warnings.value = res.warnings ?? [];
      generatedRust.value = res.generated_rust;
    } catch {
      // Non-fatal
    }
  }

  watch(
    code,
    (nextCode) => {
      if (suppressCodeWatch) return;

      window.clearTimeout(lintTimer);
      lintTimer = window.setTimeout(() => {
        void triggerLintNow();
      }, 120);

      const targetKey = dayKey.value;
      dirtyCodeByDay.set(targetKey, { code: nextCode, rev: ++codeRev });
      window.clearTimeout(saveTimer);
      saveTimer = window.setTimeout(() => {
        void flushPendingCodeSave();
      }, 300);
    },
    { flush: 'sync' },
  );

  async function setBriefViewMode(mode: BriefViewMode): Promise<void> {
    briefViewMode.value = mode;
    try {
      await vault.set('briefViewMode', mode);
    } catch {
      // Ignore UI preference storage errors
    }
  }

  function insertTemplate(templateId: string): void {
    const tpl = TEMPLATE_BY_ID.get(templateId);
    if (!tpl) return;
    code.value = tpl.code;
    showToast(`Шаблон «${tpl.title}» вставлен в редактор`);
  }

  async function persistExtractedOverrides(targetKey = dayKey.value): Promise<void> {
    try {
      const current = extractedOverrides.value;
      if (Object.keys(current).length === 0) {
        await vault.removeRecord('extractedOverrides', targetKey);
      } else {
        await vault.setRecord('extractedOverrides', targetKey, current);
      }
    } catch (err) {
      showToast(`Не удалось сохранить правки примера: ${formatError(err)}`);
    }
  }

  async function persistCustomTests(targetKey = dayKey.value): Promise<void> {
    try {
      await vault.setRecord(
        'customTests',
        targetKey,
        customTests.value.map((tc) => ({ ...tc })),
      );
    } catch (err) {
      showToast(`Не удалось сохранить свои тесты: ${formatError(err)}`);
    }
  }

  async function updateTestCase(
    id: string,
    patch: Partial<Pick<TestCase, 'input' | 'expectedAnswer' | 'part' | 'label'>>,
  ): Promise<void> {
    if (switchingDepth > 0) return;
    const exIdx = extractedTests.value.findIndex((t) => t.id === id);
    if (exIdx >= 0) {
      const base = baseExtractedTests.value.find((t) => t.id === id);
      const prev = extractedTests.value[exIdx]!;
      const updated = { ...prev, ...patch };
      extractedTests.value[exIdx] = updated;

      const nextOverrides = { ...extractedOverrides.value };
      if (
        base &&
        updated.input === base.input &&
        updated.expectedAnswer === base.expectedAnswer &&
        updated.part === base.part &&
        updated.label === base.label
      ) {
        delete nextOverrides[id];
      } else {
        nextOverrides[id] = {
          ...(nextOverrides[id] ?? {}),
          ...patch,
        };
      }
      extractedOverrides.value = nextOverrides;
      await persistExtractedOverrides();
      return;
    }
    const cIdx = customTests.value.findIndex((t) => t.id === id);
    if (cIdx >= 0) {
      const prev = customTests.value[cIdx]!;
      customTests.value[cIdx] = { ...prev, ...patch };
      await persistCustomTests();
    }
  }

  async function resetExtractedTest(id: string): Promise<void> {
    if (switchingDepth > 0) return;
    if (!(id in extractedOverrides.value)) return;
    const nextOverrides = { ...extractedOverrides.value };
    delete nextOverrides[id];
    extractedOverrides.value = nextOverrides;
    rebuildExtractedTestsWithOverrides();
    await persistExtractedOverrides();
    showToast('Пример сброшен к исходному виду');
  }

  async function promoteExtractedTestToCustom(id: string): Promise<void> {
    if (switchingDepth > 0) return;
    const tc = extractedTests.value.find((t) => t.id === id);
    if (!tc) return;
    const newId = `custom-${Date.now().toString(36)}`;
    customTests.value.push({
      id: newId,
      part: tc.part,
      label: `${tc.label} (копия)`,
      input: tc.input,
      expectedAnswer: tc.expectedAnswer,
      confidence: 'custom',
      source: 'custom',
      contextSnippet: 'Скопировано из примера задачи',
      isCustom: true,
    });
    await persistCustomTests();
    showToast('Пример скопирован в «Свои тесты»');
  }

  async function addCustomTest(part: 1 | 2 = 1): Promise<void> {
    if (switchingDepth > 0) return;
    const id = `custom-${Date.now().toString(36)}`;
    customTests.value.push({
      id,
      part,
      label: `Свой тест #${customTests.value.length + 1}`,
      input: brief.value?.primaryExampleInput ?? '',
      expectedAnswer: '',
      confidence: 'custom',
      source: 'custom',
      contextSnippet: 'Пользовательский тест',
      isCustom: true,
    });
    await persistCustomTests();
  }

  async function removeCustomTest(id: string): Promise<void> {
    if (switchingDepth > 0) return;
    customTests.value = customTests.value.filter((t) => t.id !== id);
    if (inspectedTargetId.value === id) {
      inspectedTargetId.value = null;
      visMaximized.value = false;
      activeBottomTab.value = 'output';
    }
    const nextResults = { ...runResults.value };
    delete nextResults[id];
    runResults.value = nextResults;
    await persistCustomTests();
  }

  async function runExampleSuite(onlyCaseId?: string): Promise<void> {
    if (switchingDepth > 0 || isRunning.value) return;
    const ctx = captureContext();
    const targets = onlyCaseId
      ? allTestCases.value.filter((tc) => tc.id === onlyCaseId)
      : allTestCases.value;
    if (targets.length === 0) {
      showToast('Нет тест-кейсов для запуска — добавьте свой тест');
      return;
    }

    if (onlyCaseId) {
      inspectedTargetId.value = onlyCaseId;
      exampleOutputCollapsed.value = false;
      if (onlyCaseId in runResults.value) {
        const nextResults = { ...runResults.value };
        delete nextResults[onlyCaseId];
        runResults.value = nextResults;
      }
    }

    const suiteInputs: SuiteTestCaseInput[] = targets.map((tc) => ({
      id: tc.id,
      label: tc.label,
      kind: 'example',
      partFilter: tc.part,
      input: tc.input,
      expectedPart1: tc.part === 1 && tc.expectedAnswer ? tc.expectedAnswer : undefined,
      expectedPart2: tc.part === 2 && tc.expectedAnswer ? tc.expectedAnswer : undefined,
      maxSteps: 20_000_000,
    }));

    const capturedBlock = ctx?.blockName ?? blockName.value;
    const capturedCode = code.value;
    const projectOpts = currentProjectOptions();
    const capturedSource = sourceRevision;
    const myRunId = ++runSeq;
    const isStillCurrent = () => myRunId === runSeq && (!ctx || isActiveContext(ctx));

    isRunning.value = true;
    if (onlyCaseId) {
      activeRunningCaseId.value = onlyCaseId;
    }
    try {
      let suiteHadVis = false;
      const { check, cancelled } = await wasmRunner.runSuite(
        capturedBlock,
        capturedCode,
        suiteInputs,
        {
          ...(projectOpts ?? {}),
          onCompiled: (chk) => {
            if (!isStillCurrent() || capturedSource !== sourceRevision) return;
            lintOk.value = chk.ok;
            diagnostics.value = chk.diagnostics;
            warnings.value = chk.warnings ?? [];
            generatedRust.value = chk.generated_rust;
          },
          onCaseStart: (caseId) => {
            if (!isStillCurrent() || capturedSource !== sourceRevision) return;
            activeRunningCaseId.value = caseId;
          },
          onCaseDone: (result) => {
            if (!isStillCurrent() || capturedSource !== sourceRevision) return;
            runResults.value = { ...runResults.value, [result.caseId]: result };
            if (hasVisScenes(result)) {
              suiteHadVis = true;
              if (onlyCaseId || !inspectedTargetId.value || !hasVisScenes(inspectedCaseResult.value)) {
                inspectedTargetId.value = result.caseId;
              }
              activeBottomTab.value = 'vis';
              exampleOutputCollapsed.value = false;
            } else if (onlyCaseId || inspectedTargetId.value === result.caseId) {
              activeBottomTab.value = 'output';
              visMaximized.value = false;
            }
          },
        },
      );

      if (!isStillCurrent() || capturedSource !== sourceRevision) return;

      if (cancelled) {
        if (onlyCaseId && !runResults.value[onlyCaseId]) {
          const targetCase = targets[0]!;
          runResults.value = {
            ...runResults.value,
            [onlyCaseId]: {
              caseId: targetCase.id,
              label: targetCase.label,
              kind: 'example',
              partFilter: targetCase.part,
              status: 'cancelled',
              setupMs: 0,
              setupOutput: null,
              part1: null,
              part2: null,
              runtimeError: null,
              runtimeErrorLine: null,
            },
          };
        }
        showToast('Выполнение остановлено (WASM-воркер перезапущен)');
      } else if (!check.ok) {
        activeBottomTab.value = 'output';
        visMaximized.value = false;
        showToast(`Ошибки компиляции: ${check.diagnostics.length}`);
      } else if (!suiteHadVis && activeBottomTab.value === 'vis' && !hasVisScenes(inspectedCaseResult.value)) {
        activeBottomTab.value = 'output';
        visMaximized.value = false;
      }
    } catch (err) {
      if (isStillCurrent()) {
        showToast(err instanceof Error ? err.message : 'Ошибка запуска WASM');
      }
    } finally {
      if (isStillCurrent()) {
        isRunning.value = false;
        activeRunningCaseId.value = null;
        if (deferredLintAfterRun && wasmReady.value) {
          deferredLintAfterRun = false;
          void triggerLintNow();
        }
      }
    }
  }

  async function loadPersonalInput(
    ctxOverride?: PuzzleContext,
    expectedRunId?: number,
  ): Promise<string | null> {
    const ctx = ctxOverride ?? captureContext();
    const s = snapshot.value;
    if (!ctx || !s || ctx.year === null || ctx.day === null) {
      personalInputError.value = 'Откройте страницу конкретного дня Advent of Code';
      return null;
    }
    if (personalInput.value !== null) {
      if (expectedRunId !== undefined && expectedRunId !== runSeq) return null;
      return isActiveContext(ctx) ? personalInput.value : null;
    }

    personalInputLoading.value = true;
    personalInputError.value = null;
    try {
      const text = await pageClient.fetchPersonalInput(ctx.userHash, ctx.year, ctx.day);
      if (!isActiveContext(ctx)) return null;
      personalInput.value = text;
      const upgradedShape = advisor.computeInputShape(text, 'personal');
      inputShape.value = upgradedShape;
      if (brief.value && snapshot.value) {
        recommendations.value = advisor.recommend(snapshot.value, brief.value, upgradedShape);
      }
      if (expectedRunId !== undefined && expectedRunId !== runSeq) return null;
      return text;
    } catch (err) {
      if (isActiveContext(ctx)) {
        personalInputError.value =
          err instanceof Error ? err.message : 'Не удалось загрузить личный input.txt';
      }
      return null;
    } finally {
      if (isActiveContext(ctx)) {
        personalInputLoading.value = false;
      }
    }
  }

  async function runOnPersonalInput(): Promise<void> {
    if (switchingDepth > 0 || isRunning.value) return;
    const ctx = captureContext();
    const snap = snapshot.value;
    if (!ctx || !snap || ctx.year === null || ctx.day === null) {
      personalInputError.value = 'Откройте страницу конкретного дня Advent of Code';
      return;
    }

    const myRunId = ++runSeq;
    const isStillCurrent = () => myRunId === runSeq && isActiveContext(ctx);

    isRunning.value = true;
    activeRunningCaseId.value = 'personal-input';
    try {
      const inputText = await loadPersonalInput(ctx, myRunId);
      if (!inputText || !isStillCurrent()) return;

      const currentSnap = snapshot.value ?? snap;
      const capturedSolved = { ...currentSnap.solvedAnswers };
      const capturedCode = code.value;
      const projectOpts = currentProjectOptions();
      const capturedSource = sourceRevision;

      const suiteInputs: SuiteTestCaseInput[] = [
        {
          id: 'personal-input',
          label: 'Мой input.txt',
          kind: 'personal',
          partFilter: 0,
          input: inputText,
          expectedPart1: capturedSolved.part1 ?? undefined,
          expectedPart2: capturedSolved.part2 ?? undefined,
          maxSteps: 1_000_000_000,
        },
      ];

      const { check, results, cancelled } = await wasmRunner.runSuite(
        ctx.blockName,
        capturedCode,
        suiteInputs,
        {
          ...(projectOpts ?? {}),
          caseTimeoutMs: PERSONAL_CASE_TIMEOUT_MS,
          onCompiled: (chk) => {
            if (!isStillCurrent() || capturedSource !== sourceRevision) return;
            lintOk.value = chk.ok;
            diagnostics.value = chk.diagnostics;
            warnings.value = chk.warnings ?? [];
            generatedRust.value = chk.generated_rust;
          },
          onCaseDone: (result) => {
            if (!isStillCurrent() || capturedSource !== sourceRevision) return;
            personalResult.value = result;
            if (hasVisScenes(result)) {
              inspectedTargetId.value = PERSONAL_INPUT_TARGET_ID;
              activeBottomTab.value = 'vis';
              exampleOutputCollapsed.value = false;
            } else if (
              inspectedTargetId.value === PERSONAL_INPUT_TARGET_ID &&
              activeBottomTab.value === 'vis'
            ) {
              activeBottomTab.value = 'output';
              visMaximized.value = false;
            }
          },
        },
      );
      if (!isStillCurrent() || capturedSource !== sourceRevision) return;

      if (cancelled) {
        showToast('Выполнение на личном вводе остановлено');
      } else if (!check.ok) {
        if (
          inspectedTargetId.value === PERSONAL_INPUT_TARGET_ID &&
          activeBottomTab.value === 'vis'
        ) {
          activeBottomTab.value = 'output';
          visMaximized.value = false;
        }
        showToast(`Ошибки компиляции: ${check.diagnostics.length}`);
      } else if (results[0]) {
        personalResult.value = results[0];
        if (hasVisScenes(results[0])) {
          inspectedTargetId.value = PERSONAL_INPUT_TARGET_ID;
          activeBottomTab.value = 'vis';
          exampleOutputCollapsed.value = false;
        }
      }
    } catch (err) {
      if (isStillCurrent()) {
        showToast(err instanceof Error ? err.message : 'Ошибка выполнения на личном вводе');
      }
    } finally {
      if (isStillCurrent()) {
        isRunning.value = false;
        activeRunningCaseId.value = null;
        if (deferredLintAfterRun && wasmReady.value) {
          deferredLintAfterRun = false;
          void triggerLintNow();
        }
      }
    }
  }

  function killExecution(): void {
    const activeId = activeRunningCaseId.value;
    ++runSeq;
    wasmRunner.kill();
    isRunning.value = false;
    activeRunningCaseId.value = null;
    if (activeId && activeId !== PERSONAL_INPUT_TARGET_ID && !runResults.value[activeId]) {
      const targetCase = allTestCases.value.find((tc) => tc.id === activeId);
      if (targetCase) {
        runResults.value = {
          ...runResults.value,
          [activeId]: {
            caseId: targetCase.id,
            label: targetCase.label,
            kind: 'example',
            partFilter: targetCase.part,
            status: 'cancelled',
            setupMs: 0,
            setupOutput: null,
            part1: null,
            part2: null,
            runtimeError: null,
            runtimeErrorLine: null,
          },
        };
      }
    }
    if (deferredLintAfterRun && wasmReady.value) {
      deferredLintAfterRun = false;
      void triggerLintNow();
    } else {
      deferredLintAfterRun = false;
    }
    showToast('Выполнение мгновенно прервано · WASM-воркер готов');
  }

  async function highlightBlock(blockId: string | null): Promise<void> {
    await pageClient.highlightSourceNode(blockId);
  }

  async function fillAnswerOnPage(part: 1 | 2, value: string): Promise<void> {
    const ctx = captureContext();
    if (!ctx || ctx.year === null || ctx.day === null) return;
    const res = await pageClient.fillAnswerInput(ctx.year, ctx.day, part, value);
    if (!isActiveContext(ctx)) return;
    if (res.ok) {
      showToast(`Ответ «${value}» подставлен в поле Part ${part} на странице AoC`);
    } else {
      showToast(res.reason ?? 'Не удалось заполнить поле на странице');
    }
  }

  function submitVerdictLabel(verdict: AnswerSubmitVerdict, fallbackMsg: string): string {
    switch (verdict) {
      case 'correct':
        return '★ Верный ответ! Страница AoC обновляется…';
      case 'too-high':
        return '↑ Ответ слишком большой';
      case 'too-low':
        return '↓ Ответ слишком маленький';
      case 'wrong':
        return '✕ Неверный ответ';
      case 'cooldown':
        return '⏳ Слишком частая отправка — подождите немного';
      case 'already-solved':
        return '✓ Эта часть уже решена на Advent of Code';
      default:
        return fallbackMsg || 'Ответ отправлен на Advent of Code';
    }
  }

  async function submitAnswerOnPage(part: 1 | 2, value: string): Promise<void> {
    const trimmed = value.trim();
    const ctx = captureContext();
    if (!trimmed || !ctx || ctx.year === null || ctx.day === null) return;
    if (submittingPart.value !== null) return;

    const partField = part === 1 ? 'part1' : 'part2';
    if (submittedAnswers.value[partField].some((rec) => rec.value === trimmed)) {
      showToast('Этот результат уже отправлялся ранее');
      return;
    }

    const mySubmitSeq = ++submitSeq;
    submittingPart.value = part;
    try {
      const res = await pageClient.submitAnswer(ctx.year, ctx.day, part, trimmed);
      const stillCurrent = mySubmitSeq === submitSeq && isActiveContext(ctx);
      if (!res.ok) {
        if (stillCurrent) {
          showToast(res.reason ?? 'Не удалось отправить ответ на Advent of Code');
        }
        return;
      }

      const toastText = submitVerdictLabel(res.verdict, res.message);
      if (stillCurrent) {
        lastSubmitNotice.value = {
          part,
          verdict: res.verdict,
          text: res.message || toastText,
        };
        showToast(toastText);
      }

      // Persist all evaluated answers (excluding temporary cooldowns) so identical results aren't resent
      if (res.verdict !== 'cooldown') {
        const key = `${ctx.userHash}:${ctx.year}:${ctx.day}:p${part}`;
        const record: SubmittedAnswerRecord = {
          value: trimmed,
          verdict: res.verdict,
          message: res.message,
          submittedAt: Date.now(),
        };

        // Update in-memory state FIRST so a storage failure never leaves Submit enabled after AoC accepted POST
        let baseList: SubmittedAnswerRecord[] = [];
        if (stillCurrent) {
          baseList = submittedAnswers.value[partField].filter((r) => r.value !== trimmed);
          submittedAnswers.value = {
            ...submittedAnswers.value,
            [partField]: [...baseList, record],
          };
        }

        try {
          const existing = normalizeStoredArray<SubmittedAnswerRecord>(
            await vault.getRecord('submittedAnswers', key),
          );
          const filtered = existing.filter((r) => r.value !== trimmed);
          const nextList = [...filtered, record];
          await vault.setRecord('submittedAnswers', key, nextList);
          if (mySubmitSeq === submitSeq && isActiveContext(ctx)) {
            submittedAnswers.value = {
              ...submittedAnswers.value,
              [partField]: nextList,
            };
          }
        } catch {
          // In-memory state is already updated; ignore storage quota failure after successful AoC POST
        }
      }
    } catch (err) {
      if (mySubmitSeq === submitSeq && isActiveContext(ctx)) {
        showToast(err instanceof Error ? err.message : 'Ошибка отправки ответа на Advent of Code');
      }
    } finally {
      if (mySubmitSeq === submitSeq && isActiveContext(ctx)) {
        submittingPart.value = null;
      }
    }
  }

  async function toggleLeftSection(section: 'brief' | 'advisor'): Promise<void> {
    const next = {
      ...leftSectionsOpen.value,
      [section]: !leftSectionsOpen.value[section],
    };
    leftSectionsOpen.value = next;
    try {
      await vault.set('leftSidebarSections', next);
    } catch {
      // Ignore UI preference storage errors
    }
  }

  async function setSplitRatios(
    next: [number, number, number],
    persist = false,
  ): Promise<void> {
    const normalized = normalizeSplitRatios(next);
    splitRatios.value = normalized;
    if (persist) {
      try {
        await vault.set('splitRatios', normalized);
      } catch {
        // Ignore UI preference storage errors
      }
    }
  }

  function openVisualization(targetId: string): void {
    inspectedTargetId.value = targetId;
    activeBottomTab.value = 'vis';
    exampleOutputCollapsed.value = false;
    if (typeof document !== 'undefined') {
      const narrowCodeTab = document.querySelector<HTMLButtonElement>(
        '[data-testid="narrow-tab-code"]',
      );
      if (narrowCodeTab && narrowCodeTab.getAttribute('aria-selected') !== 'true') {
        narrowCodeTab.click();
      }
    }
  }

  function setActiveBottomTab(tab: StudioBottomTab): void {
    activeBottomTab.value = tab;
    if (tab !== 'vis') {
      visMaximized.value = false;
    }
    if (exampleOutputCollapsed.value) {
      exampleOutputCollapsed.value = false;
    }
  }

  function setVisMaximized(maximized: boolean): void {
    visMaximized.value = maximized;
    if (maximized) {
      activeBottomTab.value = 'vis';
      exampleOutputCollapsed.value = false;
    }
  }

  function toggleExampleOutputCollapse(): void {
    exampleOutputCollapsed.value = !exampleOutputCollapsed.value;
    if (exampleOutputCollapsed.value) {
      visMaximized.value = false;
    }
  }

  function closeExampleOutput(): void {
    inspectedTargetId.value = null;
    exampleOutputCollapsed.value = false;
    visMaximized.value = false;
    activeBottomTab.value = 'output';
  }

  async function setLeftSidebarSplitPct(pct: number, persist = false): Promise<void> {
    const clamped = clampLeftSidebarSplitPct(pct);
    leftSidebarSplitPct.value = clamped;
    if (persist) {
      try {
        await vault.set('leftSidebarSplitPct', clamped);
      } catch {
        // Ignore UI preference storage errors
      }
    }
  }

  async function setExampleOutputSplitPct(pct: number, persist = false): Promise<void> {
    const clamped = clampExampleOutputSplitPct(pct);
    exampleOutputSplitPct.value = clamped;
    if (persist) {
      try {
        await vault.set('exampleOutputSplitPct', clamped);
      } catch {
        // Ignore UI preference storage errors
      }
    }
  }

  async function rerunInspectedCase(): Promise<void> {
    if (!inspectedTargetId.value) return;
    if (inspectedTargetId.value === PERSONAL_INPUT_TARGET_ID) {
      await runOnPersonalInput();
      return;
    }
    await runExampleSuite(inspectedTargetId.value);
  }

  if (getCurrentInstance()) {
    provide(STUDIO_VIS_BRIDGE_KEY, {
      inspectedTargetId,
      activeBottomTab,
      visMaximized,
      personalResult,
      openVisualization,
      setActiveBottomTab,
      setVisMaximized,
    });
  }

  function notifyBriefCopied(payload: { mode: BriefViewMode; ok: boolean }): void {
    if (payload.ok) {
      showToast(
        payload.mode === 'ru'
          ? 'Выжимка условия (RU) скопирована для LLM'
          : 'Выжимка условия (EN) скопирована для LLM',
      );
    } else {
      showToast('Не удалось скопировать условие в буфер обмена');
    }
  }

  let sourceRevision = 0;
  let exportRevision = 0;
  watch([dayKey, code, profile, projectFiles], () => {
    ++sourceRevision;
    runResults.value = {};
    personalResult.value = null;
    ++exportRevision;
    ++checkSeq;
    ++lintSeq;
    generatedRust.value = '';
  }, { flush: 'sync' });

  async function rustExport(): Promise<{ name: string; content: string } | null> {
    const revision = ++exportRevision;
    const block = blockName.value;
    const name = block + '.rs';
    const source = code.value;
    if (!Object.keys(projectFiles.value).length) {
      return { name, content: formatRustDayFile(block, source, profile.value) };
    }
    try {
      const result = await wasmRunner.check(block, source, currentProjectOptions());
      if (revision !== exportRevision) return null;
      diagnostics.value = result.diagnostics;
      warnings.value = result.warnings ?? [];
      lintOk.value = result.ok;
      if (!result.ok || !result.generated_rust.trim()) {
        showToast('Не удалось экспортировать проект. Исправьте ошибки компиляции.');
        return null;
      }
      generatedRust.value = result.generated_rust;
      return { name, content: result.generated_rust };
    } catch (err) {
      if (revision === exportRevision) showToast(formatError(err));
      return null;
    }
  }

  async function copyRustDayFile(): Promise<string> {
    const file = await rustExport();
    if (!file) return '';
    const ok = await copyTextToClipboard(file.content);
    if (ok) {
      showToast(`Скопирован файл ${file.name}`);
    } else {
      showToast(`Не удалось скопировать ${file.name}`);
    }
    return file.content;
  }

  async function downloadRustDayFile(): Promise<void> {
    const file = await rustExport();
    if (!file) return;
    const { name, content } = file;
    const blob = new Blob([content], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = name;
    a.click();
    URL.revokeObjectURL(url);
    showToast(`Сохранён ${name}`);
  }

  const onVisibilityChange = () => {
    if (document.visibilityState === 'hidden') {
      void flushPendingCodeSave();
    }
  };
  const onPageHide = () => {
    void flushPendingCodeSave();
  };

  onMounted(async () => {
    document.addEventListener('visibilitychange', onVisibilityChange);
    window.addEventListener('pagehide', onPageHide);

    unsubscribeSnapshot = pageClient.onSnapshotChanged((nextSnap) => {
      void applySnapshot(nextSnap);
    });

    // Probe Chrome built-in translator asynchronously so Mojo IPC never delays WASM or DOM snapshot
    void translator
      .getProgress()
      .then((progress) => {
        translationProgress.value = progress;
      })
      .catch(() => {
        translationProgress.value = {
          availability: 'fallback',
          downloadPercent: null,
          engineLabel: 'Офлайн-глоссарий (EN + RU)',
        };
      });

    const loadMode = vault
      .get('briefViewMode')
      .then((savedMode) => {
        if (savedMode === 'ru' || savedMode === 'en') {
          briefViewMode.value = savedMode;
        } else if (savedMode !== undefined) {
          briefViewMode.value = 'ru';
        }
      })
      .catch(() => undefined);

    const loadSidebarSections = vault
      .get('leftSidebarSections')
      .then((savedSections) => {
        if (
          savedSections &&
          typeof savedSections.brief === 'boolean' &&
          typeof savedSections.advisor === 'boolean'
        ) {
          leftSectionsOpen.value = {
            brief: savedSections.brief,
            advisor: savedSections.advisor,
          };
        }
      })
      .catch(() => undefined);

    const loadSplitRatios = vault
      .get('splitRatios')
      .then((savedRatios) => {
        if (savedRatios) {
          splitRatios.value = normalizeSplitRatios(savedRatios);
        }
      })
      .catch(() => undefined);

    const loadLeftSidebarSplit = vault
      .get('leftSidebarSplitPct')
      .then((savedPct) => {
        if (typeof savedPct === 'number' && Number.isFinite(savedPct)) {
          leftSidebarSplitPct.value = clampLeftSidebarSplitPct(savedPct);
        }
      })
      .catch(() => undefined);

    const loadOutputSplit = vault
      .get('exampleOutputSplitPct')
      .then((savedPct) => {
        if (typeof savedPct === 'number' && Number.isFinite(savedPct)) {
          exampleOutputSplitPct.value = clampExampleOutputSplitPct(savedPct);
        }
      })
      .catch(() => undefined);

    // Initialize WASM worker + load AoC page snapshot immediately in parallel
    const bootWasm = wasmRunner
      .init()
      .then(() => {
        wasmReady.value = true;
        wasmBootError.value = null;
        return triggerLintNow();
      })
      .catch((err) => {
        wasmBootError.value = err instanceof Error ? err.message : 'Ошибка загрузки WASM';
      });

    await Promise.all([
      loadMode,
      loadSidebarSections,
      loadSplitRatios,
      loadLeftSidebarSplit,
      loadOutputSplit,
      bootWasm,
      refreshSnapshot(false),
    ]);
  });

  onBeforeUnmount(() => {
    document.removeEventListener('visibilitychange', onVisibilityChange);
    window.removeEventListener('pagehide', onPageHide);
    window.clearTimeout(lintTimer);
    window.clearTimeout(saveTimer);
    window.clearTimeout(toastTimer);
    window.clearTimeout(navResetTimer);
    void flushPendingCodeSave();
    unsubscribeSnapshot?.();
    pageClient.dispose?.();
    wasmRunner.dispose();
  });

  return {
    snapshot,
    availableYears,
    availableYearsLoading,
    navigatingToYear,
    availableDays,
    availableDaysLoading,
    navigatingToDay,
    leftSectionsOpen,
    splitRatios,
    brief,
    briefViewMode,
    translationProgress,
    translatedBlocks,
    translating,
    pageError,
    saveError,
    inputShape,
    recommendations,
    extractedTests,
    modifiedExtractedIds,
    customTests,
    allTestCases,
    personalInput,
    personalInputLoading,
    personalInputError,
    submittedAnswers,
    submittingPart,
    lastSubmitNotice,
    code,
    profile,
    projectFiles,
    activeFile,
    generatedRust,
    diagnostics,
    warnings,
    liveSymbols,
    lintOk,
    isRunning,
    wasmReady,
    wasmBootError,
    runResults,
    personalResult,
    activeRunningCaseId,
    inspectedTargetId,
    inspectedCaseId,
    inspectedTestCase,
    inspectedCaseResult,
    activeBottomTab,
    visMaximized,
    exampleOutputCollapsed,
    leftSidebarSplitPct,
    exampleOutputSplitPct,
    toastMessage,
    blockName,
    dayKey,
    testSummary,
    setBriefViewMode,
    setProfile,
    setActiveFile,
    addProjectFile,
    updateProjectFile,
    removeProjectFile,
    activateBuiltInTranslator,
    refreshSnapshot,
    retryCodeSave,
    discardUnsavedAndContinue,
    selectYear,
    selectDay,
    toggleLeftSection,
    setSplitRatios,
    setLeftSidebarSplitPct,
    toggleExampleOutputCollapse,
    closeExampleOutput,
    openVisualization,
    setActiveBottomTab,
    setVisMaximized,
    setExampleOutputSplitPct,
    rerunInspectedCase,
    refreshGeneratedRust,
    insertTemplate,
    updateTestCase,
    resetExtractedTest,
    promoteExtractedTestToCustom,
    addCustomTest,
    removeCustomTest,
    runExampleSuite,
    runOnPersonalInput,
    killExecution,
    highlightBlock,
    fillAnswerOnPage,
    submitAnswerOnPage,
    copyRustDayFile,
    notifyBriefCopied,
    downloadRustDayFile,
    showToast,
  };
}
