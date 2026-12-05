import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type {
  AlgoRecommendation,
  AnswerSubmitVerdict,
  AvailableDay,
  AvailableYear,
  CaseExecutionResult,
  InputShape,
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

export function formatRustDayFile(blockName: string, rawCode: string): string {
  const trimmed = rawCode.trim();
  if (/^\s*(?:use\s+aoclang::aoc;|aoc!\s*\{)/.test(trimmed)) {
    return `${trimmed}\n`;
  }
  const indented = trimmed
    .split('\n')
    .map((line) => (line.trim().length > 0 ? `    ${line}` : ''))
    .join('\n');
  return `use aoclang::aoc;\n\naoc! { ${blockName} {\n${indented}\n}}\n`;
}

function hashText(s: string): string {
  let h = 2166136261;
  for (let i = 0; i < s.length; i += 1) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  return (h >>> 0).toString(36);
}

export const DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT = 38;
export const MIN_EXAMPLE_OUTPUT_SPLIT_PCT = 18;
export const MAX_EXAMPLE_OUTPUT_SPLIT_PCT = 78;

function clampExampleOutputSplitPct(pct: number): number {
  if (!Number.isFinite(pct)) return DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT;
  return Math.max(
    MIN_EXAMPLE_OUTPUT_SPLIT_PCT,
    Math.min(MAX_EXAMPLE_OUTPUT_SPLIT_PCT, Number(pct.toFixed(2))),
  );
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

  // Advisor state
  const inputShape = ref<InputShape | null>(null);
  const recommendations = ref<AlgoRecommendation[]>([]);

  // Test cases & Personal Input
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
  const generatedRust = ref<string>('');
  const diagnostics = ref<WasmDiagnostic[]>([]);
  const liveSymbols = ref<WasmSymbolInfo[]>([]);
  const lintOk = ref(true);
  const isRunning = ref(false);
  const wasmReady = ref(false);
  const wasmBootError = ref<string | null>(null);
  const runResults = ref<Record<string, CaseExecutionResult>>({});
  const personalResult = ref<CaseExecutionResult | null>(null);
  const activeRunningCaseId = ref<string | null>(null);
  const inspectedCaseId = ref<string | null>(null);
  const exampleOutputCollapsed = ref(false);
  const exampleOutputSplitPct = ref(DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT);
  const toastMessage = ref<string | null>(null);

  let lintTimer: number | undefined;
  let saveTimer: number | undefined;
  let toastTimer: number | undefined;
  let navResetTimer: number | undefined;
  let snapshotSeq = 0;
  let lintSeq = 0;
  let suppressCodeWatch = false;
  let pendingCodeSave: { key: string; code: string } | null = null;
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

  const allTestCases = computed<TestCase[]>(() => [
    ...extractedTests.value,
    ...customTests.value,
  ]);

  const inspectedTestCase = computed<TestCase | null>(() => {
    const id = inspectedCaseId.value;
    if (!id) return null;
    return allTestCases.value.find((tc) => tc.id === id) ?? null;
  });

  const inspectedCaseResult = computed<CaseExecutionResult | null>(() => {
    const id = inspectedCaseId.value;
    if (!id) return null;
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

  function showToast(msg: string): void {
    toastMessage.value = msg;
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      toastMessage.value = null;
    }, 2800);
  }

  async function flushPendingCodeSave(): Promise<void> {
    window.clearTimeout(saveTimer);
    if (!pendingCodeSave) return;
    const toSave = pendingCodeSave;
    pendingCodeSave = null;
    const saved = (await vault.get('codeByDay')) ?? {};
    await vault.set('codeByDay', { ...saved, [toSave.key]: toSave.code });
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
    let savedTitles = (await vault.get('dayTitlesByKey')) ?? {};
    if (seq !== snapshotSeq) return;

    if (snap.isPuzzlePage && snap.day !== null && snap.title) {
      const titleKey = `${year}-${String(snap.day).padStart(2, '0')}`;
      if (savedTitles[titleKey] !== snap.title) {
        savedTitles = { ...savedTitles, [titleKey]: snap.title };
        await vault.set('dayTitlesByKey', savedTitles);
        if (seq !== snapshotSeq) return;
      }
    }

    if (snap.isCalendarPage && snap.calendarDays) {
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
      availableDays.value = mergeAvailableDays(year, availableDays.value, snap, savedTitles);
    }

    availableDaysLoading.value = true;
    try {
      const fetched = await pageClient.getAvailableDays(year, { forceRefresh });
      if (seq !== snapshotSeq) return;
      availableDays.value = mergeAvailableDays(year, fetched, snap, savedTitles);
      availableDaysYear.value = year;
    } catch {
      if (seq !== snapshotSeq) return;
      availableDays.value = mergeAvailableDays(year, availableDays.value, snap, savedTitles);
    } finally {
      if (seq === snapshotSeq) {
        availableDaysLoading.value = false;
      }
    }
  }

  async function translateCurrentBrief(seq = snapshotSeq): Promise<void> {
    const b = brief.value;
    const s = snapshot.value;
    if (!b || !s) return;

    translating.value = true;
    try {
      const nextMap: Record<string, TranslatedBlock> = {};
      for (const part of b.parts) {
        for (const item of part.items) {
          if (item.kind !== 'block') continue;
          const blk = item.block;
          const cacheKey = `brief:ru:v1:${s.year ?? 0}:${s.day ?? 0}:${part.part}:${blk.id}:${hashText(blk.html)}`;
          const translated = await translator.translateBlock(blk, cacheKey);
          if (seq !== snapshotSeq) return;
          nextMap[blk.id] = translated;
        }
      }
      if (seq === snapshotSeq) {
        translatedBlocks.value = nextMap;
      }
    } finally {
      if (seq === snapshotSeq) {
        translating.value = false;
      }
    }
  }

  async function activateBuiltInTranslator(): Promise<void> {
    translationProgress.value = await translator.ensureReady((p) => {
      translationProgress.value = p;
    });
    await translateCurrentBrief(snapshotSeq);
  }

  async function applySnapshot(snap: RawPuzzleSnapshot, forceRefreshDays = false): Promise<void> {
    const seq = ++snapshotSeq;
    await flushPendingCodeSave();
    if (seq !== snapshotSeq) return;

    window.clearTimeout(navResetTimer);
    navigatingToDay.value = null;
    navigatingToYear.value = null;

    snapshot.value = snap;
    pageError.value = null;
    liveSymbols.value = [];
    runResults.value = {};
    inspectedCaseId.value = null;
    exampleOutputCollapsed.value = false;
    personalResult.value = null;
    personalInput.value = null;
    personalInputError.value = null;
    submittingPart.value = null;
    lastSubmitNotice.value = null;

    const purified = purifier.purify(snap);
    brief.value = purified;
    extractedTests.value = purified.testCases.map((tc) => ({ ...tc }));

    const key =
      snap.year !== null && snap.day !== null
        ? `${snap.year}-${String(snap.day).padStart(2, '0')}`
        : 'scratch';

    // Load saved code and custom tests for this day
    const savedCodes = (await vault.get('codeByDay')) ?? {};
    if (seq !== snapshotSeq) return;
    suppressCodeWatch = true;
    code.value = savedCodes[key] ?? buildDefaultStarterCode(snap.year, snap.day);
    suppressCodeWatch = false;

    const savedCustom = (await vault.get('customTestsByDay')) ?? {};
    if (seq !== snapshotSeq) return;
    customTests.value = normalizeStoredArray<TestCase>(savedCustom[key]).map((tc) => ({ ...tc }));

    // Check if personal input is already cached locally & load past submitted answers
    if (snap.year !== null && snap.day !== null) {
      const cachedInputs = (await vault.get('personalInputByKey')) ?? {};
      if (seq !== snapshotSeq) return;
      const cachedPersonal = cachedInputs[`${snap.userHash}:${snap.year}:${snap.day}`];
      if (cachedPersonal) {
        personalInput.value = cachedPersonal;
      }

      const savedSubmits = (await vault.get('submittedAnswersByKey')) ?? {};
      if (seq !== snapshotSeq) return;
      const p1Key = `${snap.userHash}:${snap.year}:${snap.day}:p1`;
      const p2Key = `${snap.userHash}:${snap.year}:${snap.day}:p2`;
      submittedAnswers.value = {
        part1: normalizeStoredArray<SubmittedAnswerRecord>(savedSubmits[p1Key]),
        part2: normalizeStoredArray<SubmittedAnswerRecord>(savedSubmits[p2Key]),
      };
    } else {
      submittedAnswers.value = { part1: [], part2: [] };
    }

    // Compute InputShape & Top-3 Algorithm Recommendations
    const shapeSource = personalInput.value ?? purified.primaryExampleInput ?? '';
    const shapeKind: 'example' | 'personal' = personalInput.value ? 'personal' : 'example';
    const shape = shapeSource ? advisor.computeInputShape(shapeSource, shapeKind) : null;
    inputShape.value = shape;
    recommendations.value = advisor.recommend(snap, purified, shape ?? undefined);

    // Kick off lint + translation + available years/days in parallel
    void triggerLintNow();
    void translateCurrentBrief(seq);
    void loadAvailableYears(snap, seq, forceRefreshDays);
    void loadAvailableDays(snap, seq, forceRefreshDays);
  }

  async function refreshSnapshot(forceRefreshDays = true): Promise<void> {
    try {
      const snap = await pageClient.getSnapshot();
      await applySnapshot(snap, forceRefreshDays);
    } catch (err) {
      pageError.value =
        err instanceof Error ? err.message : 'Не удалось прочитать страницу Advent of Code';
    }
  }

  async function selectYear(year: number): Promise<void> {
    const s = snapshot.value;
    if (s?.year === year) return;

    await flushPendingCodeSave();

    if (isRunning.value) {
      wasmRunner.kill();
      isRunning.value = false;
      activeRunningCaseId.value = null;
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

    await flushPendingCodeSave();

    if (isRunning.value) {
      wasmRunner.kill();
      isRunning.value = false;
      activeRunningCaseId.value = null;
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

  async function triggerLintNow(): Promise<void> {
    if (!wasmReady.value) return;
    const seq = ++lintSeq;
    try {
      const res = await wasmRunner.lint(blockName.value, code.value);
      if (seq !== lintSeq) return;
      lintOk.value = res.ok;
      diagnostics.value = res.diagnostics;
      if (res.ok || res.symbols.length > 0) {
        liveSymbols.value = res.symbols;
      }
    } catch {
      // Ignore superseded/cancelled lint
    }
  }

  async function refreshGeneratedRust(): Promise<void> {
    if (!wasmReady.value) return;
    try {
      const res = await wasmRunner.check(blockName.value, code.value);
      lintOk.value = res.ok;
      diagnostics.value = res.diagnostics;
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
      pendingCodeSave = { key: targetKey, code: nextCode };
      window.clearTimeout(saveTimer);
      saveTimer = window.setTimeout(() => {
        void flushPendingCodeSave();
      }, 300);
    },
    { flush: 'sync' },
  );

  async function setBriefViewMode(mode: BriefViewMode): Promise<void> {
    briefViewMode.value = mode;
    await vault.set('briefViewMode', mode);
  }

  function insertTemplate(templateId: string): void {
    const tpl = TEMPLATE_BY_ID.get(templateId);
    if (!tpl) return;
    code.value = tpl.code;
    showToast(`Шаблон «${tpl.title}» вставлен в редактор`);
  }

  async function updateTestCase(id: string, patch: Partial<Pick<TestCase, 'input' | 'expectedAnswer' | 'part' | 'label'>>): Promise<void> {
    const exIdx = extractedTests.value.findIndex((t) => t.id === id);
    if (exIdx >= 0) {
      const prev = extractedTests.value[exIdx]!;
      extractedTests.value[exIdx] = { ...prev, ...patch };
      return;
    }
    const cIdx = customTests.value.findIndex((t) => t.id === id);
    if (cIdx >= 0) {
      const prev = customTests.value[cIdx]!;
      customTests.value[cIdx] = { ...prev, ...patch };
      await persistCustomTests();
    }
  }

  async function addCustomTest(part: 1 | 2 = 1): Promise<void> {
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
    customTests.value = customTests.value.filter((t) => t.id !== id);
    if (inspectedCaseId.value === id) {
      inspectedCaseId.value = null;
    }
    const nextResults = { ...runResults.value };
    delete nextResults[id];
    runResults.value = nextResults;
    await persistCustomTests();
  }

  async function persistCustomTests(): Promise<void> {
    const saved = (await vault.get('customTestsByDay')) ?? {};
    const normalizedSaved: Record<string, TestCase[]> = {};
    for (const [k, v] of Object.entries(saved)) {
      normalizedSaved[k] = normalizeStoredArray<TestCase>(v);
    }
    normalizedSaved[dayKey.value] = customTests.value.map((tc) => ({ ...tc }));
    await vault.set('customTestsByDay', normalizedSaved);
  }

  async function runExampleSuite(onlyCaseId?: string): Promise<void> {
    if (isRunning.value) return;
    const targets = onlyCaseId
      ? allTestCases.value.filter((tc) => tc.id === onlyCaseId)
      : allTestCases.value;
    if (targets.length === 0) {
      showToast('Нет тест-кейсов для запуска — добавьте свой тест');
      return;
    }

    if (onlyCaseId) {
      inspectedCaseId.value = onlyCaseId;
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

    isRunning.value = true;
    if (onlyCaseId) {
      activeRunningCaseId.value = onlyCaseId;
    }
    try {
      const { check, cancelled } = await wasmRunner.runSuite(
        blockName.value,
        code.value,
        suiteInputs,
        {
          onCompiled: (chk) => {
            lintOk.value = chk.ok;
            diagnostics.value = chk.diagnostics;
            generatedRust.value = chk.generated_rust;
          },
          onCaseStart: (caseId) => {
            activeRunningCaseId.value = caseId;
          },
          onCaseDone: (result) => {
            runResults.value = { ...runResults.value, [result.caseId]: result };
          },
        },
      );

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
        showToast(`Ошибки компиляции: ${check.diagnostics.length}`);
      }
    } catch (err) {
      showToast(err instanceof Error ? err.message : 'Ошибка запуска WASM');
    } finally {
      isRunning.value = false;
      activeRunningCaseId.value = null;
    }
  }

  async function loadPersonalInput(): Promise<string | null> {
    const s = snapshot.value;
    if (!s || s.year === null || s.day === null) {
      personalInputError.value = 'Откройте страницу конкретного дня Advent of Code';
      return null;
    }
    if (personalInput.value) return personalInput.value;

    personalInputLoading.value = true;
    personalInputError.value = null;
    try {
      const text = await pageClient.fetchPersonalInput(s.year, s.day);
      personalInput.value = text;
      const upgradedShape = advisor.computeInputShape(text, 'personal');
      inputShape.value = upgradedShape;
      if (brief.value) {
        recommendations.value = advisor.recommend(s, brief.value, upgradedShape);
      }
      return text;
    } catch (err) {
      personalInputError.value =
        err instanceof Error ? err.message : 'Не удалось загрузить личный input.txt';
      return null;
    } finally {
      personalInputLoading.value = false;
    }
  }

  async function runOnPersonalInput(): Promise<void> {
    if (isRunning.value) return;
    const inputText = await loadPersonalInput();
    if (!inputText) return;

    const suiteInputs: SuiteTestCaseInput[] = [
      {
        id: 'personal-input',
        label: 'Мой input.txt',
        kind: 'personal',
        partFilter: 0,
        input: inputText,
        expectedPart1: snapshot.value?.solvedAnswers.part1 ?? undefined,
        expectedPart2: snapshot.value?.solvedAnswers.part2 ?? undefined,
        maxSteps: 1_000_000_000,
      },
    ];

    isRunning.value = true;
    activeRunningCaseId.value = 'personal-input';
    try {
      const { check, results, cancelled } = await wasmRunner.runSuite(
        blockName.value,
        code.value,
        suiteInputs,
        {
          onCompiled: (chk) => {
            lintOk.value = chk.ok;
            diagnostics.value = chk.diagnostics;
            generatedRust.value = chk.generated_rust;
          },
          onCaseDone: (result) => {
            personalResult.value = result;
          },
        },
      );
      if (cancelled) {
        showToast('Выполнение на личном вводе остановлено');
      } else if (!check.ok) {
        showToast(`Ошибки компиляции: ${check.diagnostics.length}`);
      } else if (results[0]) {
        personalResult.value = results[0];
      }
    } catch (err) {
      showToast(err instanceof Error ? err.message : 'Ошибка выполнения на личном вводе');
    } finally {
      isRunning.value = false;
      activeRunningCaseId.value = null;
    }
  }

  function killExecution(): void {
    wasmRunner.kill();
    isRunning.value = false;
    activeRunningCaseId.value = null;
    showToast('Выполнение мгновенно прервано · WASM-воркер готов');
  }

  async function highlightBlock(blockId: string | null): Promise<void> {
    await pageClient.highlightSourceNode(blockId);
  }

  async function fillAnswerOnPage(part: 1 | 2, value: string): Promise<void> {
    const res = await pageClient.fillAnswerInput(part, value);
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
    const s = snapshot.value;
    if (!trimmed || !s || s.year === null || s.day === null) return;
    if (submittingPart.value !== null) return;

    const partField = part === 1 ? 'part1' : 'part2';
    if (submittedAnswers.value[partField].some((rec) => rec.value === trimmed)) {
      showToast('Этот результат уже отправлялся ранее');
      return;
    }

    submittingPart.value = part;
    try {
      const res = await pageClient.submitAnswer(part, trimmed);
      if (!res.ok) {
        showToast(res.reason ?? 'Не удалось отправить ответ на Advent of Code');
        return;
      }

      const toastText = submitVerdictLabel(res.verdict, res.message);
      lastSubmitNotice.value = {
        part,
        verdict: res.verdict,
        text: res.message || toastText,
      };
      showToast(toastText);

      // Persist all evaluated answers (excluding temporary cooldowns) so identical results aren't resent
      if (res.verdict !== 'cooldown') {
        const key = `${s.userHash}:${s.year}:${s.day}:p${part}`;
        const record: SubmittedAnswerRecord = {
          value: trimmed,
          verdict: res.verdict,
          message: res.message,
          submittedAt: Date.now(),
        };
        const allSaved = (await vault.get('submittedAnswersByKey')) ?? {};
        const normalizedSaved: Record<string, SubmittedAnswerRecord[]> = {};
        for (const [k, v] of Object.entries(allSaved)) {
          normalizedSaved[k] = normalizeStoredArray<SubmittedAnswerRecord>(v);
        }
        const filtered = (normalizedSaved[key] ?? []).filter((r) => r.value !== trimmed);
        const nextList = [...filtered, record];
        normalizedSaved[key] = nextList;
        await vault.set('submittedAnswersByKey', normalizedSaved);

        if (
          snapshot.value &&
          snapshot.value.year === s.year &&
          snapshot.value.day === s.day &&
          snapshot.value.userHash === s.userHash
        ) {
          submittedAnswers.value = {
            ...submittedAnswers.value,
            [partField]: nextList,
          };
        }
      }
    } catch (err) {
      showToast(err instanceof Error ? err.message : 'Ошибка отправки ответа на Advent of Code');
    } finally {
      submittingPart.value = null;
    }
  }

  async function toggleLeftSection(section: 'brief' | 'advisor'): Promise<void> {
    const next = {
      ...leftSectionsOpen.value,
      [section]: !leftSectionsOpen.value[section],
    };
    leftSectionsOpen.value = next;
    await vault.set('leftSidebarSections', next);
  }

  function toggleExampleOutputCollapse(): void {
    exampleOutputCollapsed.value = !exampleOutputCollapsed.value;
  }

  function closeExampleOutput(): void {
    inspectedCaseId.value = null;
    exampleOutputCollapsed.value = false;
  }

  async function setExampleOutputSplitPct(pct: number, persist = false): Promise<void> {
    const clamped = clampExampleOutputSplitPct(pct);
    exampleOutputSplitPct.value = clamped;
    if (persist) {
      await vault.set('exampleOutputSplitPct', clamped);
    }
  }

  async function rerunInspectedCase(): Promise<void> {
    if (!inspectedCaseId.value) return;
    await runExampleSuite(inspectedCaseId.value);
  }

  async function copyRustDayFile(): Promise<string> {
    const content = formatRustDayFile(blockName.value, code.value);
    try {
      await navigator.clipboard.writeText(content);
      showToast(`Скопирован файл ${blockName.value}.rs`);
    } catch {
      showToast(`Сформирован ${blockName.value}.rs`);
    }
    return content;
  }

  function downloadRustDayFile(): void {
    const content = formatRustDayFile(blockName.value, code.value);
    const blob = new Blob([content], { type: 'text/plain;charset=utf-8' });
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = `${blockName.value}.rs`;
    a.click();
    URL.revokeObjectURL(url);
    showToast(`Сохранён ${blockName.value}.rs`);
  }

  onMounted(async () => {
    unsubscribeSnapshot = pageClient.onSnapshotChanged((nextSnap) => {
      void applySnapshot(nextSnap);
    });

    // Probe Chrome built-in translator asynchronously so Mojo IPC never delays WASM or DOM snapshot
    void translator.getProgress().then((progress) => {
      translationProgress.value = progress;
    });

    const loadMode = vault.get('briefViewMode').then((savedMode) => {
      if (savedMode === 'ru' || savedMode === 'en') {
        briefViewMode.value = savedMode;
      } else if (savedMode !== undefined) {
        briefViewMode.value = 'ru';
      }
    });

    const loadSidebarSections = vault.get('leftSidebarSections').then((savedSections) => {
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
    });

    const loadOutputSplit = vault.get('exampleOutputSplitPct').then((savedPct) => {
      if (typeof savedPct === 'number' && Number.isFinite(savedPct)) {
        exampleOutputSplitPct.value = clampExampleOutputSplitPct(savedPct);
      }
    });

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
      loadOutputSplit,
      bootWasm,
      refreshSnapshot(false),
    ]);
  });

  onBeforeUnmount(() => {
    window.clearTimeout(lintTimer);
    window.clearTimeout(saveTimer);
    window.clearTimeout(toastTimer);
    window.clearTimeout(navResetTimer);
    void flushPendingCodeSave();
    unsubscribeSnapshot?.();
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
    brief,
    briefViewMode,
    translationProgress,
    translatedBlocks,
    translating,
    pageError,
    inputShape,
    recommendations,
    extractedTests,
    customTests,
    allTestCases,
    personalInput,
    personalInputLoading,
    personalInputError,
    submittedAnswers,
    submittingPart,
    lastSubmitNotice,
    code,
    generatedRust,
    diagnostics,
    liveSymbols,
    lintOk,
    isRunning,
    wasmReady,
    wasmBootError,
    runResults,
    personalResult,
    activeRunningCaseId,
    inspectedCaseId,
    inspectedTestCase,
    inspectedCaseResult,
    exampleOutputCollapsed,
    exampleOutputSplitPct,
    toastMessage,
    blockName,
    testSummary,
    setBriefViewMode,
    activateBuiltInTranslator,
    refreshSnapshot,
    selectYear,
    selectDay,
    toggleLeftSection,
    toggleExampleOutputCollapse,
    closeExampleOutput,
    setExampleOutputSplitPct,
    rerunInspectedCase,
    refreshGeneratedRust,
    insertTemplate,
    updateTestCase,
    addCustomTest,
    removeCustomTest,
    runExampleSuite,
    runOnPersonalInput,
    killExecution,
    highlightBlock,
    fillAnswerOnPage,
    submitAnswerOnPage,
    copyRustDayFile,
    downloadRustDayFile,
    showToast,
  };
}
