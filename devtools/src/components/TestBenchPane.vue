<script setup lang="ts">
import { computed, inject, ref } from 'vue';
import {
  PERSONAL_INPUT_TARGET_ID,
  STUDIO_VIS_BRIDGE_KEY,
} from '@/composables/useStudioState';
import type {
  AnswerSubmitVerdict,
  CaseExecutionResult,
  RawPuzzleSnapshot,
  SubmittedAnswerRecord,
  TestCase,
} from '@/core/domain/schemas';
import AsciiGridView from './AsciiGridView.vue';

const props = withDefaults(
  defineProps<{
    snapshot: RawPuzzleSnapshot | null;
    testCases: TestCase[];
    runResults: Record<string, CaseExecutionResult>;
    personalResult: CaseExecutionResult | null;
    personalInputLoading: boolean;
    personalInputError: string | null;
    activeRunningCaseId: string | null;
    inspectedCaseId?: string | null;
    testSummary: { total: number; passed: number; failed: number };
    submittedAnswers: { part1: SubmittedAnswerRecord[]; part2: SubmittedAnswerRecord[] };
    submittingPart: 1 | 2 | null;
    lastSubmitNotice: { part: 1 | 2; verdict: AnswerSubmitVerdict; text: string } | null;
    modifiedExtractedIds?: Record<string, boolean>;
  }>(),
  {
    inspectedCaseId: null,
    modifiedExtractedIds: () => ({}),
  },
);

const emit = defineEmits<{
  runCase: [caseId: string];
  runPersonal: [];
  addCustomTest: [part: 1 | 2];
  removeCustomTest: [caseId: string];
  resetExtractedTest: [caseId: string];
  promoteExtractedTest: [caseId: string];
  updateTest: [caseId: string, patch: Partial<Pick<TestCase, 'input' | 'expectedAnswer' | 'part'>>];
  fillAnswer: [part: 1 | 2, value: string];
  submitAnswer: [part: 1 | 2, value: string];
  jumpToLine: [line: number];
  openVis: [targetId: string];
}>();

const visBridge = inject(STUDIO_VIS_BRIDGE_KEY, null);
const activeInspectedId = computed(
  () => props.inspectedCaseId ?? visBridge?.inspectedTargetId.value ?? null,
);

function hasVisTrace(res: CaseExecutionResult | null | undefined): boolean {
  return Boolean(res?.vis && res.vis.scenes.length > 0);
}

function requestOpenVis(targetId: string): void {
  visBridge?.openVisualization(targetId);
  emit('openVis', targetId);
}

const editingId = ref<string | null>(null);

function findSubmittedRecord(part: 1 | 2, answer: string | null | undefined): SubmittedAnswerRecord | null {
  const trimmed = answer?.trim();
  if (!trimmed) return null;
  const list = part === 1 ? props.submittedAnswers.part1 : props.submittedAnswers.part2;
  return list.find((rec) => rec.value === trimmed) ?? null;
}

function canSubmitAnswer(part: 1 | 2, answer: string | null | undefined): boolean {
  const trimmed = answer?.trim();
  if (!trimmed) return false;
  if (!props.snapshot?.isPuzzlePage) return false;
  if (props.snapshot.activeSubmitLevel !== part) return false;
  return findSubmittedRecord(part, trimmed) === null;
}

function submittedBadgeLabel(verdict: AnswerSubmitVerdict): string {
  switch (verdict) {
    case 'correct':
      return '★ Принято';
    case 'too-high':
      return '↑ Слишком велико';
    case 'too-low':
      return '↓ Слишком мало';
    case 'wrong':
      return '✕ Неверно';
    case 'already-solved':
      return '✓ Решено';
    default:
      return 'Отправлено';
  }
}

function submittedBadgeClass(verdict: AnswerSubmitVerdict): string {
  if (verdict === 'correct' || verdict === 'already-solved') return 'pill-pass';
  if (verdict === 'wrong' || verdict === 'too-high' || verdict === 'too-low') return 'pill-fail';
  return 'pill-neutral';
}

function formatMs(ms: number): string {
  if (ms < 0.01) return '<0.01 ms';
  return `${ms.toFixed(2)} ms`;
}

function statusBadgeText(res: CaseExecutionResult | undefined, isRunning: boolean): string {
  if (isRunning) return 'Выполняется…';
  if (!res) return 'Ожидает';
  switch (res.status) {
    case 'pass':
      return 'PASS';
    case 'fail':
      return 'FAIL';
    case 'error':
      return 'ОШИБКА';
    case 'cancelled':
      return 'ОСТАНОВЛЕН';
    default:
      return 'ГОТОВО';
  }
}

async function copyText(val: string): Promise<void> {
  try {
    await navigator.clipboard.writeText(val);
  } catch {
    // Fallback ignored in headless
  }
}
</script>

<template>
  <section class="bench-pane" data-testid="test-bench">
    <div class="bench-header">
      <div class="bench-title-wrap">
        <span class="bench-title">Тесты и Вывод</span>
        <span
          v-if="testSummary.total > 0"
          class="summary-pill"
          :class="
            testSummary.failed > 0
              ? 'pill-fail'
              : testSummary.passed === testSummary.total
                ? 'pill-pass'
                : 'pill-neutral'
          "
          data-testid="test-summary-pill"
        >
          {{ testSummary.passed }}/{{ testSummary.total }} PASS
        </span>
      </div>
      <button
        type="button"
        class="btn-add"
        data-testid="add-custom-test-btn"
        @click="emit('addCustomTest', snapshot?.activeSubmitLevel ?? 1)"
      >
        + Тест
      </button>
    </div>

    <div class="bench-scroll">
      <!-- Personal Input Execution Card -->
      <article
        class="result-card personal-card"
        :class="{ 'is-inspected': activeInspectedId === PERSONAL_INPUT_TARGET_ID }"
        data-testid="personal-result-card"
      >
        <div class="card-head">
          <span class="card-label">⚡ Мой input.txt</span>
          <div class="card-controls">
            <button
              v-if="hasVisTrace(personalResult)"
              type="button"
              class="btn-vis-pill"
              data-testid="open-personal-vis-btn"
              title="Открыть интерактивную визуализацию личного ввода"
              @click="requestOpenVis(PERSONAL_INPUT_TARGET_ID)"
            >
              📊 Визуализация
            </button>
            <button
              type="button"
              class="btn-mini"
              data-testid="personal-card-run-btn"
              :disabled="personalInputLoading"
              @click="emit('runPersonal')"
            >
              {{ personalInputLoading ? 'Загрузка…' : 'Запустить' }}
            </button>
          </div>
        </div>

        <p v-if="personalInputError" class="err-text">{{ personalInputError }}</p>

        <div v-else-if="personalResult" class="personal-body">
          <div class="timing-row">
            <span class="time-chip">common: {{ formatMs(personalResult.setupMs) }}</span>
            <span v-if="personalResult.part1" class="time-chip">
              part1: {{ formatMs(personalResult.part1.ms) }}
            </span>
            <span v-if="personalResult.part2" class="time-chip">
              part2: {{ formatMs(personalResult.part2.ms) }}
            </span>
          </div>

          <div v-if="personalResult.part1" class="answer-block" data-testid="personal-part1">
            <div class="answer-row">
              <span class="part-tag">Part 1</span>
              <code class="answer-val">{{ personalResult.part1.answer ?? '—' }}</code>
              <span
                v-if="personalResult.part1.expected"
                class="match-chip"
                :class="personalResult.part1.matched ? 'pill-pass' : 'pill-fail'"
              >
                {{ personalResult.part1.matched ? '✓ Совпал' : `≠ ${personalResult.part1.expected}` }}
              </span>
              <div class="answer-actions">
                <button
                  v-if="personalResult.part1.answer"
                  type="button"
                  class="btn-tiny"
                  data-testid="copy-answer-p1"
                  @click="copyText(personalResult.part1.answer)"
                >
                  Копировать
                </button>
                <button
                  v-if="canSubmitAnswer(1, personalResult.part1.answer)"
                  type="button"
                  class="btn-tiny btn-submit"
                  data-testid="submit-answer-p1"
                  :disabled="submittingPart !== null"
                  @click="emit('submitAnswer', 1, personalResult.part1.answer!)"
                >
                  {{ submittingPart === 1 ? 'Отправка…' : 'Отправить' }}
                </button>
                <span
                  v-else-if="
                    snapshot?.activeSubmitLevel === 1 &&
                    findSubmittedRecord(1, personalResult.part1.answer)
                  "
                  class="match-chip"
                  :class="submittedBadgeClass(findSubmittedRecord(1, personalResult.part1.answer)!.verdict)"
                  data-testid="submitted-badge-p1"
                >
                  {{ submittedBadgeLabel(findSubmittedRecord(1, personalResult.part1.answer)!.verdict) }}
                </span>
                <button
                  v-if="personalResult.part1.answer && snapshot?.activeSubmitLevel === 1"
                  type="button"
                  class="btn-tiny btn-fill"
                  data-testid="fill-answer-p1"
                  @click="emit('fillAnswer', 1, personalResult.part1.answer)"
                >
                  На страницу ↗
                </button>
              </div>
            </div>
            <p
              v-if="lastSubmitNotice?.part === 1"
              class="submit-notice"
              :class="`notice-${lastSubmitNotice.verdict}`"
              data-testid="submit-notice-p1"
            >
              {{ lastSubmitNotice.text }}
            </p>
            <AsciiGridView :output="personalResult.part1.output" />
          </div>

          <div v-if="personalResult.part2" class="answer-block" data-testid="personal-part2">
            <div class="answer-row">
              <span class="part-tag">Part 2</span>
              <code class="answer-val">{{ personalResult.part2.answer ?? '—' }}</code>
              <span
                v-if="personalResult.part2.expected"
                class="match-chip"
                :class="personalResult.part2.matched ? 'pill-pass' : 'pill-fail'"
              >
                {{ personalResult.part2.matched ? '✓ Совпал' : `≠ ${personalResult.part2.expected}` }}
              </span>
              <div class="answer-actions">
                <button
                  v-if="personalResult.part2.answer"
                  type="button"
                  class="btn-tiny"
                  data-testid="copy-answer-p2"
                  @click="copyText(personalResult.part2.answer)"
                >
                  Копировать
                </button>
                <button
                  v-if="canSubmitAnswer(2, personalResult.part2.answer)"
                  type="button"
                  class="btn-tiny btn-submit"
                  data-testid="submit-answer-p2"
                  :disabled="submittingPart !== null"
                  @click="emit('submitAnswer', 2, personalResult.part2.answer!)"
                >
                  {{ submittingPart === 2 ? 'Отправка…' : 'Отправить' }}
                </button>
                <span
                  v-else-if="
                    snapshot?.activeSubmitLevel === 2 &&
                    findSubmittedRecord(2, personalResult.part2.answer)
                  "
                  class="match-chip"
                  :class="submittedBadgeClass(findSubmittedRecord(2, personalResult.part2.answer)!.verdict)"
                  data-testid="submitted-badge-p2"
                >
                  {{ submittedBadgeLabel(findSubmittedRecord(2, personalResult.part2.answer)!.verdict) }}
                </span>
                <button
                  v-if="personalResult.part2.answer && snapshot?.activeSubmitLevel === 2"
                  type="button"
                  class="btn-tiny btn-fill"
                  data-testid="fill-answer-p2"
                  @click="emit('fillAnswer', 2, personalResult.part2.answer)"
                >
                  На страницу ↗
                </button>
              </div>
            </div>
            <p
              v-if="lastSubmitNotice?.part === 2"
              class="submit-notice"
              :class="`notice-${lastSubmitNotice.verdict}`"
              data-testid="submit-notice-p2"
            >
              {{ lastSubmitNotice.text }}
            </p>
            <AsciiGridView :output="personalResult.part2.output" />
          </div>

          <button
            v-if="personalResult.runtimeError"
            type="button"
            class="runtime-err-btn"
            @click="personalResult.runtimeErrorLine && emit('jumpToLine', personalResult.runtimeErrorLine)"
          >
            {{ personalResult.runtimeError }}
          </button>
        </div>

        <p v-else class="muted-hint">
          Нажмите «⚡ Мой ввод», чтобы однократно загрузить <code>input.txt</code> с вашей сессией и
          запустить решение локально в WASM.
        </p>
      </article>

      <!-- Auto-extracted + Custom Test Cases -->
      <article
        v-for="tc in testCases"
        :key="tc.id"
        class="result-card"
        :class="{ 'is-inspected': activeInspectedId === tc.id }"
        :data-testid="`test-card-${tc.id}`"
      >
        <div class="card-head">
          <div class="card-label-group">
            <span class="part-chip">P{{ tc.part }}</span>
            <span class="card-label">{{ tc.label }}</span>
            <span
              v-if="!tc.isCustom && modifiedExtractedIds[tc.id]"
              class="modified-pill"
              :data-testid="`modified-badge-${tc.id}`"
            >
              Изменён
            </span>
          </div>
          <div class="card-controls">
            <button
              v-if="hasVisTrace(runResults[tc.id])"
              type="button"
              class="btn-vis-pill"
              :data-testid="`open-case-vis-${tc.id}`"
              title="Открыть интерактивную визуализацию этого примера"
              @click="requestOpenVis(tc.id)"
            >
              📊 Визуализация
            </button>
            <span
              class="status-pill"
              :class="`st-${activeRunningCaseId === tc.id ? 'running' : runResults[tc.id]?.status ?? 'idle'}`"
              :data-testid="`test-status-${tc.id}`"
            >
              {{ statusBadgeText(runResults[tc.id], activeRunningCaseId === tc.id) }}
            </span>
            <button
              type="button"
              class="btn-tiny"
              :data-testid="`edit-case-${tc.id}`"
              @click="editingId = editingId === tc.id ? null : tc.id"
            >
              {{ editingId === tc.id ? 'Готово' : 'Править' }}
            </button>
            <button
              v-if="!tc.isCustom && modifiedExtractedIds[tc.id]"
              type="button"
              class="btn-tiny"
              :data-testid="`reset-extracted-${tc.id}`"
              title="Вернуть исходный пример из условия"
              @click="emit('resetExtractedTest', tc.id)"
            >
              Сбросить
            </button>
            <button
              v-if="!tc.isCustom && modifiedExtractedIds[tc.id]"
              type="button"
              class="btn-tiny"
              :data-testid="`promote-extracted-${tc.id}`"
              title="Скопировать этот изменённый пример в свои тесты"
              @click="emit('promoteExtractedTest', tc.id)"
            >
              В свои тесты
            </button>
            <button
              type="button"
              class="btn-tiny"
              :data-testid="`run-case-${tc.id}`"
              title="Запустить этот пример и открыть полный вывод под кодом"
              @click="emit('runCase', tc.id)"
            >
              ▶
            </button>
            <button
              v-if="tc.isCustom"
              type="button"
              class="btn-tiny btn-del"
              @click="emit('removeCustomTest', tc.id)"
            >
              ✕
            </button>
          </div>
        </div>

        <div v-if="editingId === tc.id" class="edit-fields">
          <label class="field-label">
            <span>Входные данные примера</span>
            <textarea
              class="field-textarea"
              rows="4"
              :value="tc.input"
              @input="emit('updateTest', tc.id, { input: ($event.target as HTMLTextAreaElement).value })"
            />
          </label>
          <div class="field-inline">
            <label class="field-label">
              <span>Ожидаемый ответ</span>
              <input
                type="text"
                class="field-input"
                :value="tc.expectedAnswer"
                @input="emit('updateTest', tc.id, { expectedAnswer: ($event.target as HTMLInputElement).value })"
              />
            </label>
            <label class="field-label">
              <span>Часть</span>
              <select
                class="field-input"
                :value="tc.part"
                @change="emit('updateTest', tc.id, { part: Number(($event.target as HTMLSelectElement).value) === 2 ? 2 : 1 })"
              >
                <option :value="1">Часть 1</option>
                <option :value="2">Часть 2</option>
              </select>
            </label>
          </div>
        </div>

        <div v-else class="case-preview">
          <pre class="mini-pre"><code>{{ tc.input }}</code></pre>
          <div class="expect-row">
            <span>Ожидается: <code>{{ tc.expectedAnswer || '—' }}</code></span>
            <template v-if="runResults[tc.id]">
              <span class="got-text">
                Получено:
                <code>{{ (tc.part === 1 ? runResults[tc.id]!.part1?.answer : runResults[tc.id]!.part2?.answer) ?? '—' }}</code>
              </span>
              <span class="time-chip">
                {{ formatMs((tc.part === 1 ? runResults[tc.id]!.part1?.ms : runResults[tc.id]!.part2?.ms) ?? 0) }}
              </span>
            </template>
          </div>

          <AsciiGridView
            v-if="runResults[tc.id]"
            :output="(tc.part === 1 ? runResults[tc.id]!.part1?.output : runResults[tc.id]!.part2?.output) ?? ''"
          />

          <button
            v-if="runResults[tc.id]?.runtimeError"
            type="button"
            class="runtime-err-btn"
            @click="runResults[tc.id]?.runtimeErrorLine && emit('jumpToLine', runResults[tc.id]!.runtimeErrorLine!)"
          >
            {{ runResults[tc.id]!.runtimeError }}
          </button>
        </div>
      </article>
    </div>
  </section>
</template>

<style scoped>
.bench-pane {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  background: var(--bg-surface);
}

.bench-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.5rem 0.75rem;
  border-bottom: 1px solid var(--border-subtle);
}

.bench-title-wrap {
  display: flex;
  align-items: center;
  gap: 0.5rem;
}

.bench-title {
  font-size: var(--fs-ui);
  font-weight: 700;
}

.summary-pill {
  font-size: var(--fs-meta);
  font-weight: 700;
  font-family: var(--font-mono);
  padding: 0.12rem 0.5rem;
  border-radius: 999px;
}

.pill-pass {
  background: var(--accent-emerald-soft);
  color: var(--accent-emerald);
}

.pill-fail {
  background: var(--accent-danger-soft);
  color: var(--accent-danger);
}

.pill-neutral {
  background: var(--bg-elevated);
  color: var(--text-muted);
}

.btn-add,
.btn-mini {
  padding: 0.22rem 0.55rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: var(--fs-meta);
  font-weight: 600;
  cursor: pointer;
}

.btn-add:hover,
.btn-mini:hover {
  background: var(--bg-hover);
}

.bench-scroll {
  flex: 1;
  overflow-y: auto;
  padding: 0.7rem;
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
}

.result-card {
  padding: 0.6rem 0.7rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}

.personal-card {
  border-color: var(--accent-gold);
}

.result-card.is-inspected {
  border-color: var(--accent-emerald);
}

.card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.4rem;
  flex-wrap: wrap;
}

.card-label-group {
  display: flex;
  align-items: center;
  gap: 0.35rem;
}

.part-chip,
.part-tag {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 700;
  padding: 0.08rem 0.38rem;
  border-radius: 4px;
  background: var(--accent-sky-soft);
  color: var(--accent-sky);
}

.card-label {
  font-size: var(--fs-ui);
  font-weight: 700;
  color: var(--text-primary);
}

.modified-pill {
  font-size: var(--fs-meta);
  font-weight: 700;
  padding: 0.06rem 0.38rem;
  border-radius: 4px;
  background: var(--accent-amber-soft);
  color: var(--accent-amber);
}

.card-controls {
  display: flex;
  align-items: center;
  gap: 0.3rem;
}

.status-pill {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 700;
  padding: 0.1rem 0.45rem;
  border-radius: 4px;
}

.st-pass {
  background: var(--accent-emerald-soft);
  color: var(--accent-emerald);
}

.st-fail,
.st-error {
  background: var(--accent-danger-soft);
  color: var(--accent-danger);
}

.st-running,
.st-cancelled {
  background: var(--accent-amber-soft);
  color: var(--accent-amber);
}

.st-idle,
.st-done {
  background: var(--bg-surface);
  color: var(--text-muted);
}

.btn-tiny {
  padding: 0.16rem 0.45rem;
  border-radius: 4px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-surface);
  color: var(--text-secondary);
  font-size: var(--fs-meta);
  font-weight: 600;
  cursor: pointer;
}

.btn-tiny:hover {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.btn-vis-pill {
  padding: 0.16rem 0.52rem;
  border-radius: 999px;
  border: 1px solid #2563eb;
  background: #2563eb;
  color: #ffffff;
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 700;
  line-height: 1.25;
  cursor: pointer;
  white-space: nowrap;
  transition: background-color 120ms ease, border-color 120ms ease;
}

.btn-vis-pill:hover {
  background: #1d4ed8;
  border-color: #1d4ed8;
  color: #ffffff;
}

.btn-submit {
  border-color: var(--btn-emerald-bg);
  background: var(--btn-emerald-bg);
  color: var(--btn-on-accent);
  font-weight: 700;
  transition: background-color 120ms ease, border-color 120ms ease;
}

.btn-submit:hover:not(:disabled) {
  background: var(--btn-emerald-hover);
  border-color: var(--btn-emerald-hover);
  color: var(--btn-on-accent);
}

.btn-submit:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.submit-notice {
  margin: 0.35rem 0 0;
  padding: 0.32rem 0.5rem;
  border-radius: 4px;
  font-size: var(--fs-meta);
  line-height: 1.4;
  background: var(--bg-elevated);
  border-left: 3px solid var(--border-strong);
  color: var(--text-secondary);
}

.submit-notice.notice-correct,
.submit-notice.notice-already-solved {
  background: var(--accent-emerald-soft);
  border-left-color: var(--accent-emerald);
  color: var(--text-primary);
}

.submit-notice.notice-wrong,
.submit-notice.notice-too-high,
.submit-notice.notice-too-low {
  background: var(--accent-danger-soft);
  border-left-color: var(--accent-danger);
  color: var(--text-primary);
}

.submit-notice.notice-cooldown {
  background: var(--accent-amber-soft);
  border-left-color: var(--accent-amber);
  color: var(--text-primary);
}

.btn-fill {
  border-color: var(--accent-gold);
  background: var(--accent-gold-soft);
  color: var(--accent-gold);
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.btn-fill:hover {
  background: var(--btn-gold-solid);
  border-color: var(--btn-gold-solid);
  color: var(--btn-on-accent);
}

.btn-del {
  color: var(--accent-danger);
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.btn-del:hover {
  background: var(--btn-danger-bg);
  border-color: var(--btn-danger-bg);
  color: var(--btn-on-accent);
}

.mini-pre {
  margin: 0;
  max-height: 110px;
  overflow: auto;
  padding: 0.45rem 0.6rem;
}

.expect-row,
.timing-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.5rem;
  font-size: var(--fs-meta);
  color: var(--text-secondary);
}

.time-chip {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  color: var(--text-muted);
  margin-left: auto;
}

.personal-body {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.answer-block {
  padding: 0.45rem 0.55rem;
  border-radius: 6px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
}

.answer-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.45rem;
}

.answer-val {
  font-size: max(0.75rem, 0.95rem);
  font-weight: 700;
  color: var(--accent-emerald);
}

.answer-actions {
  display: flex;
  gap: 0.3rem;
  margin-left: auto;
}

.match-chip {
  font-size: var(--fs-meta);
  font-weight: 700;
  padding: 0.08rem 0.4rem;
  border-radius: 4px;
}

.muted-hint {
  margin: 0;
  font-size: var(--fs-ui);
  color: var(--text-muted);
}

.err-text {
  margin: 0;
  font-size: var(--fs-ui);
  color: var(--accent-danger);
}

.runtime-err-btn {
  width: 100%;
  text-align: left;
  padding: 0.45rem 0.6rem;
  border-radius: 6px;
  border: 1px solid var(--accent-danger);
  background: var(--accent-danger-soft);
  color: var(--accent-danger);
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  cursor: pointer;
}

.edit-fields {
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.field-inline {
  display: grid;
  grid-template-columns: 1fr 120px;
  gap: 0.5rem;
}

.field-label {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  font-size: var(--fs-meta);
  color: var(--text-muted);
}

.field-textarea,
.field-input {
  width: 100%;
  background: var(--bg-code);
  border: 1px solid var(--border-strong);
  border-radius: 4px;
  padding: 0.35rem 0.5rem;
  font-family: var(--font-mono);
  font-size: var(--fs-ui);
  color: var(--text-primary);
}
</style>
