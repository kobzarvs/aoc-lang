<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue';
import type {
  CaseExecutionResult,
  TestCase,
  WasmDiagnostic,
} from '@/core/domain/schemas';
import { copyTextToClipboard } from '@/core/extractor/briefMarkdown';
import AsciiGridView from './AsciiGridView.vue';

const props = withDefaults(
  defineProps<{
    testCase: TestCase;
    result: CaseExecutionResult | null;
    isRunning: boolean;
    isCaseRunning: boolean;
    wasmReady: boolean;
    diagnostics: WasmDiagnostic[];
    collapsed?: boolean;
  }>(),
  {
    collapsed: false,
  },
);

const emit = defineEmits<{
  toggleCollapse: [];
  close: [];
  rerun: [];
  jumpToLine: [line: number, file?: string];
}>();

const copied = ref(false);
let copyResetTimer: number | undefined;

const activePartNumber = computed<1 | 2>(() => {
  if (props.result?.partFilter === 1) return 1;
  if (props.result?.partFilter === 2) return 2;
  return props.testCase.part;
});

const activePart = computed(() => {
  const res = props.result;
  if (!res) return null;
  if (res.partFilter === 1) return res.part1;
  if (res.partFilter === 2) return res.part2;
  return props.testCase.part === 1 ? (res.part1 ?? res.part2) : (res.part2 ?? res.part1);
});

const hasSetupOutput = computed(() => Boolean(props.result?.setupOutput && props.result.setupOutput.length > 0));
const partOutputText = computed(() => activePart.value?.output ?? '');
const hasPartOutput = computed(() => partOutputText.value.length > 0);

const copyableOutput = computed(() => {
  const chunks: string[] = [];
  if (hasSetupOutput.value && props.result?.setupOutput) {
    chunks.push(props.result.setupOutput);
  }
  if (hasPartOutput.value) {
    chunks.push(partOutputText.value);
  }
  return chunks.join('');
});

const totalOutputLines = computed(() => countOutputLines(copyableOutput.value));

const hasCompileError = computed(
  () => !props.isCaseRunning && !props.result && props.diagnostics.length > 0,
);

const statusClass = computed(() => {
  if (props.isCaseRunning) return 'st-running';
  if (hasCompileError.value) return 'st-error';
  return `st-${props.result?.status ?? 'idle'}`;
});

const statusLabel = computed(() => {
  if (props.isCaseRunning) return 'Выполняется…';
  if (hasCompileError.value) return 'ОШИБКА';
  if (!props.result) return 'Ожидает';
  switch (props.result.status) {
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
});

function countOutputLines(text: string): number {
  if (!text) return 0;
  const trimmed = text.endsWith('\n')
    ? text.slice(0, text.endsWith('\r\n') ? -2 : -1)
    : text;
  if (trimmed.length === 0) return 1;
  return trimmed.split(/\r?\n/).length;
}

function formatMs(ms: number): string {
  if (ms < 0.01) return '<0.01 ms';
  return `${ms.toFixed(2)} ms`;
}

async function copyFullOutput(): Promise<void> {
  if (!copyableOutput.value) return;
  const ok = await copyTextToClipboard(copyableOutput.value);
  if (!ok) return;
  copied.value = true;
  window.clearTimeout(copyResetTimer);
  copyResetTimer = window.setTimeout(() => {
    copied.value = false;
  }, 1800);
}

onBeforeUnmount(() => {
  window.clearTimeout(copyResetTimer);
});
</script>

<template>
  <section
    class="example-output-pane"
    :class="{ 'is-collapsed': collapsed }"
    data-testid="example-output-pane"
  >
    <div class="output-header" :class="{ 'is-collapsed': collapsed }">
      <button
        type="button"
        class="section-toggle"
        data-testid="toggle-example-output"
        :aria-expanded="!collapsed"
        :title="collapsed ? 'Развернуть панель вывода примера' : 'Свернуть панель вывода примера'"
        @click="emit('toggleCollapse')"
      >
        <svg
          class="section-chevron"
          :class="{ expanded: !collapsed }"
          width="14"
          height="14"
          viewBox="0 0 14 14"
          fill="none"
          aria-hidden="true"
        >
          <path
            d="M5 3.25L9.25 7L5 10.75"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
        <span class="pane-title">Вывод</span>
        <span class="part-chip">P{{ testCase.part }}</span>
        <span class="case-label" data-testid="example-output-case-label">{{ testCase.label }}</span>
        <span class="status-pill" :class="statusClass" data-testid="example-output-status">
          {{ statusLabel }}
        </span>
      </button>

      <div class="header-actions">
        <span v-if="totalOutputLines > 0" class="meta-chip" data-testid="example-output-lines">
          {{ totalOutputLines }} стр.
        </span>
        <button
          type="button"
          class="btn-tiny"
          data-testid="rerun-example-output-btn"
          :disabled="isRunning || !wasmReady"
          title="Запустить этот пример снова"
          @click="emit('rerun')"
        >
          ▶
        </button>
        <button
          v-if="copyableOutput.length > 0"
          type="button"
          class="btn-tiny"
          data-testid="copy-example-output-btn"
          title="Скопировать полный вывод"
          @click="copyFullOutput"
        >
          {{ copied ? 'Скопировано' : 'Копировать' }}
        </button>
        <button
          type="button"
          class="btn-tiny btn-close"
          data-testid="close-example-output-btn"
          aria-label="Закрыть панель вывода примера"
          title="Закрыть панель вывода примера"
          @click="emit('close')"
        >
          ✕
        </button>
      </div>
    </div>

    <div v-if="!collapsed" class="output-body" data-testid="example-output-body">
      <div v-if="result" class="summary-strip" data-testid="example-output-summary">
        <span class="summary-item">
          Ожидается: <code>{{ testCase.expectedAnswer || '—' }}</code>
        </span>
        <span class="summary-item">
          Получено: <code>{{ activePart?.answer ?? '—' }}</code>
        </span>
        <span
          v-if="activePart?.expected"
          class="match-chip"
          :class="activePart.matched ? 'pill-pass' : 'pill-fail'"
        >
          {{ activePart.matched ? '✓ Совпал' : `≠ ${activePart.expected}` }}
        </span>
        <div class="timing-group">
          <span class="time-chip">common: {{ formatMs(result.setupMs) }}</span>
          <span v-if="activePart" class="time-chip">
            part{{ activePartNumber }}: {{ formatMs(activePart.ms) }}
          </span>
        </div>
      </div>

      <div class="output-scroll" data-testid="example-output-scroll">
        <p v-if="isCaseRunning && !result" class="state-hint">
          Выполнение примера в WASM…
        </p>

        <div v-else-if="hasCompileError" class="compile-errors" data-testid="example-output-compile-errors">
          <p class="state-err-title">Ошибки компиляции ({{ diagnostics.length }}):</p>
          <button
            v-for="(diag, idx) in diagnostics"
            :key="idx"
            type="button"
            class="runtime-err-btn"
            @click="diag.line > 0 && emit('jumpToLine', diag.line, diag.file)"
          >
            <template v-if="diag.file">{{ diag.file }} · </template>Строка {{ diag.line }}<template v-if="diag.col">:{{ diag.col }}</template> — {{ diag.message }}
          </button>
        </div>

        <p v-else-if="!result" class="state-hint">
          Нажмите «▶», чтобы запустить пример и увидеть полный вывод.
        </p>

        <p v-else-if="result.status === 'cancelled'" class="state-hint">
          Выполнение примера остановлено пользователем.
        </p>

        <template v-else>
          <div v-if="hasSetupOutput" class="output-section">
            <div class="section-caption">Вывод common:</div>
            <pre class="full-output-pre" data-testid="example-setup-output"><code>{{ result.setupOutput }}</code></pre>
          </div>

          <div v-if="activePart" class="output-section">
            <div v-if="activePart.interrupted" class="interrupted-banner">
              Частичный вывод (выполнение прервано ошибкой)
            </div>

            <pre
              v-if="hasPartOutput"
              class="full-output-pre"
              data-testid="example-output-pre"
            ><code>{{ partOutputText }}</code></pre>

            <p v-else-if="!result.runtimeError" class="state-hint">
              Секция <code>part{{ activePartNumber }}</code> завершилась без вывода (<code>print</code> не вызывался).
            </p>

            <AsciiGridView v-if="hasPartOutput" :output="partOutputText" />
          </div>

          <p v-else-if="!result.runtimeError && !hasSetupOutput" class="state-hint">
            В коде не определена секция <code>part{{ activePartNumber }}</code>.
          </p>

          <button
            v-if="result.runtimeError"
            type="button"
            class="runtime-err-btn"
            data-testid="example-output-runtime-error"
            @click="result.runtimeErrorLine && emit('jumpToLine', result.runtimeErrorLine)"
          >
            {{ result.runtimeError }}
          </button>
        </template>
      </div>
    </div>
  </section>
</template>

<style scoped>
.example-output-pane {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--bg-surface);
  overflow: hidden;
}

.example-output-pane.is-collapsed {
  flex: 0 0 auto;
  border-top: 1px solid var(--border-subtle);
}

.output-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.45rem;
  padding: 0.3rem 0.65rem 0.3rem 0.4rem;
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
  min-height: 36px;
}

.output-header.is-collapsed {
  border-bottom-color: transparent;
}

.output-header:hover {
  background: var(--bg-hover);
}

.section-toggle {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  flex: 1;
  min-width: 0;
  padding: 0.15rem 0.25rem;
  border: none;
  background: transparent;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
}

.section-chevron {
  color: var(--text-muted);
  flex-shrink: 0;
  transition: transform 140ms ease, color 120ms ease;
}

.section-chevron.expanded {
  transform: rotate(90deg);
}

.section-toggle:hover .section-chevron {
  color: var(--text-primary);
}

.pane-title {
  font-size: var(--fs-meta);
  font-weight: 700;
  letter-spacing: 0.03em;
  text-transform: uppercase;
  color: var(--text-primary);
  white-space: nowrap;
  flex-shrink: 0;
}

.part-chip {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 700;
  padding: 0.06rem 0.36rem;
  border-radius: 4px;
  background: var(--accent-sky-soft);
  color: var(--accent-sky);
  flex-shrink: 0;
}

.case-label {
  font-size: var(--fs-meta);
  font-weight: 600;
  color: var(--text-secondary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}

.status-pill {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 700;
  padding: 0.08rem 0.42rem;
  border-radius: 4px;
  white-space: nowrap;
  flex-shrink: 0;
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

.header-actions {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  flex-shrink: 0;
}

.meta-chip {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  color: var(--text-muted);
  white-space: nowrap;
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
  white-space: nowrap;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.btn-tiny:hover:not(:disabled) {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.btn-tiny:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-close:hover {
  border-color: var(--accent-danger);
  color: var(--accent-danger);
}

.output-body {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  background: var(--bg-code);
}

.summary-strip {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.5rem;
  padding: 0.35rem 0.75rem;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-subtle);
  font-size: var(--fs-meta);
  color: var(--text-secondary);
  flex-shrink: 0;
}

.summary-item {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  font-size: var(--fs-meta);
}

.match-chip {
  font-size: var(--fs-meta);
  font-weight: 700;
  padding: 0.06rem 0.4rem;
  border-radius: 4px;
}

.pill-pass {
  background: var(--accent-emerald-soft);
  color: var(--accent-emerald);
}

.pill-fail {
  background: var(--accent-danger-soft);
  color: var(--accent-danger);
}

.timing-group {
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
  margin-left: auto;
}

.time-chip {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  color: var(--text-muted);
  white-space: nowrap;
}

.output-scroll {
  flex: 1;
  min-height: 0;
  overflow: auto;
  padding: 0.6rem 0.75rem;
  display: flex;
  flex-direction: column;
  gap: 0.5rem;
}

.output-section {
  display: flex;
  flex-direction: column;
  gap: 0.35rem;
}

.section-caption {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 700;
  color: var(--text-muted);
}

.interrupted-banner {
  padding: 0.28rem 0.55rem;
  border-radius: 4px;
  background: var(--accent-amber-soft);
  border-left: 3px solid var(--accent-amber);
  color: var(--text-primary);
  font-size: var(--fs-meta);
  font-weight: 600;
}

.full-output-pre {
  margin: 0;
  padding: 0.55rem 0.7rem;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  overflow-x: auto;
  white-space: pre;
  line-height: 1.5;
  font-size: max(0.75rem, 0.875rem);
  color: var(--text-primary);
}

.full-output-pre code {
  font-size: max(0.75rem, 0.875rem);
  color: inherit;
}

.state-hint {
  margin: 0;
  font-size: var(--fs-ui);
  color: var(--text-muted);
}

.compile-errors {
  display: flex;
  flex-direction: column;
  gap: 0.4rem;
}

.state-err-title {
  margin: 0;
  font-size: var(--fs-meta);
  font-weight: 700;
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
</style>
