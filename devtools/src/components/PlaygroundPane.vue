<script setup lang="ts">
import { computed, onBeforeUnmount, ref, useTemplateRef, watch } from 'vue';
import {
  DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT,
  MAX_EXAMPLE_OUTPUT_SPLIT_PCT,
  MIN_EXAMPLE_OUTPUT_SPLIT_PCT,
} from '@/composables/useStudioState';
import type {
  CaseExecutionResult,
  TestCase,
  WasmDiagnostic,
  WasmSymbolInfo,
} from '@/core/domain/schemas';
import CodeEditor from '@/editor/CodeEditor.vue';
import ExampleOutputPane from './ExampleOutputPane.vue';

const props = withDefaults(
  defineProps<{
    code: string;
    generatedRust: string;
    blockName: string;
    theme: 'dark' | 'light';
    diagnostics: WasmDiagnostic[];
    warnings?: WasmDiagnostic[];
    symbols: WasmSymbolInfo[];
    lintOk: boolean;
    isRunning: boolean;
    wasmReady: boolean;
    expanded?: boolean;
    inspectedTestCase?: TestCase | null;
    inspectedResult?: CaseExecutionResult | null;
    activeRunningCaseId?: string | null;
    outputCollapsed?: boolean;
    outputSplitPct?: number;
  }>(),
  {
    warnings: () => [],
    expanded: false,
    inspectedTestCase: null,
    inspectedResult: null,
    activeRunningCaseId: null,
    outputCollapsed: false,
    outputSplitPct: DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT,
  },
);

const emit = defineEmits<{
  'update:code': [value: string];
  runExamples: [];
  runPersonal: [];
  killRun: [];
  openGeneratedRust: [];
  toggleExpand: [];
  toggleOutputCollapse: [];
  closeOutput: [];
  rerunInspected: [];
  updateOutputSplitPct: [pct: number, persist: boolean];
}>();

const SASH_HEIGHT_PX = 7;
const MIN_PANE_PX = 96;

const activeTab = ref<'aoc' | 'rust'>('aoc');
const editorRef = useTemplateRef<InstanceType<typeof CodeEditor>>('editor');
const splitHostRef = useTemplateRef<HTMLDivElement>('splitHost');
const draggingOutput = ref(false);

let dragStartY = 0;
let dragStartPct = DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT;
let lastDraggedPct = DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT;
let didDragMove = false;
let activePointerId: number | null = null;
let activeSashEl: HTMLElement | null = null;

const hasOutputPanel = computed(() => props.inspectedTestCase !== null);

watch(activeTab, (tab) => {
  if (tab === 'rust') {
    emit('openGeneratedRust');
  }
});

function computeClampedOutputPct(candidatePct: number, usableHeight: number): number {
  const minPct =
    usableHeight > MIN_PANE_PX * 2 + 20
      ? Math.max(MIN_EXAMPLE_OUTPUT_SPLIT_PCT, (MIN_PANE_PX / usableHeight) * 100)
      : MIN_EXAMPLE_OUTPUT_SPLIT_PCT;
  const maxPct =
    usableHeight > MIN_PANE_PX * 2 + 20
      ? Math.min(MAX_EXAMPLE_OUTPUT_SPLIT_PCT, 100 - (MIN_PANE_PX / usableHeight) * 100)
      : MAX_EXAMPLE_OUTPUT_SPLIT_PCT;
  return Math.max(minPct, Math.min(maxPct, Number(candidatePct.toFixed(2))));
}

function onWindowPointerMove(event: PointerEvent): void {
  if (!draggingOutput.value || !splitHostRef.value) return;
  const height = splitHostRef.value.getBoundingClientRect().height;
  const usableHeight = height - SASH_HEIGHT_PX;
  if (usableHeight <= 0) return;
  const deltaY = event.clientY - dragStartY;
  const nextPct = computeClampedOutputPct(
    dragStartPct - (deltaY / usableHeight) * 100,
    usableHeight,
  );
  didDragMove = true;
  lastDraggedPct = nextPct;
  emit('updateOutputSplitPct', nextPct, false);
}

function cleanupOutputDragListeners(): void {
  window.removeEventListener('pointermove', onWindowPointerMove);
  window.removeEventListener('pointerup', stopOutputDrag);
  window.removeEventListener('pointercancel', stopOutputDrag);
  if (activeSashEl && activePointerId !== null) {
    try {
      if (activeSashEl.hasPointerCapture?.(activePointerId)) {
        activeSashEl.releasePointerCapture?.(activePointerId);
      }
    } catch {
      // Ignore synthetic pointer capture release errors
    }
  }
  activeSashEl = null;
  activePointerId = null;
}

function stopOutputDrag(): void {
  if (!draggingOutput.value) return;
  draggingOutput.value = false;
  cleanupOutputDragListeners();
  if (didDragMove) {
    emit('updateOutputSplitPct', lastDraggedPct, true);
  }
}

function startOutputDrag(event: PointerEvent): void {
  if (event.pointerType === 'mouse' && event.button !== 0) return;
  event.preventDefault();
  const target = event.currentTarget as HTMLElement | null;
  activeSashEl = target;
  activePointerId = event.pointerId;
  try {
    target?.setPointerCapture?.(event.pointerId);
  } catch {
    // Ignore synthetic PointerEvents without active pointer capture
  }
  draggingOutput.value = true;
  didDragMove = false;
  dragStartY = event.clientY;
  dragStartPct = props.outputSplitPct;
  lastDraggedPct = props.outputSplitPct;
  window.addEventListener('pointermove', onWindowPointerMove);
  window.addEventListener('pointerup', stopOutputDrag);
  window.addEventListener('pointercancel', stopOutputDrag);
}

function onOutputResizerKeyDown(event: KeyboardEvent): void {
  const usableHeight = (splitHostRef.value?.getBoundingClientRect().height ?? 0) - SASH_HEIGHT_PX;
  if (event.key === 'ArrowUp') {
    event.preventDefault();
    const next =
      usableHeight > 0
        ? computeClampedOutputPct(props.outputSplitPct + 4, usableHeight)
        : props.outputSplitPct + 4;
    emit('updateOutputSplitPct', next, true);
  } else if (event.key === 'ArrowDown') {
    event.preventDefault();
    const next =
      usableHeight > 0
        ? computeClampedOutputPct(props.outputSplitPct - 4, usableHeight)
        : props.outputSplitPct - 4;
    emit('updateOutputSplitPct', next, true);
  } else if (event.key === 'Home') {
    event.preventDefault();
    const next = usableHeight > 0 ? computeClampedOutputPct(0, usableHeight) : 18;
    emit('updateOutputSplitPct', next, true);
  } else if (event.key === 'End') {
    event.preventDefault();
    const next = usableHeight > 0 ? computeClampedOutputPct(100, usableHeight) : 72;
    emit('updateOutputSplitPct', next, true);
  }
}

function resetOutputSplit(): void {
  emit('updateOutputSplitPct', DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT, true);
}

function jumpToDiagnostic(line: number): void {
  activeTab.value = 'aoc';
  editorRef.value?.jumpToLine(line);
}

function onEditorTabKeyDown(event: KeyboardEvent): void {
  const tabs: Array<'aoc' | 'rust'> = ['aoc', 'rust'];
  const curIdx = tabs.indexOf(activeTab.value);
  let nextIdx = -1;
  if (event.key === 'ArrowRight' || event.key === 'ArrowDown') {
    nextIdx = (curIdx + 1) % tabs.length;
  } else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') {
    nextIdx = (curIdx - 1 + tabs.length) % tabs.length;
  } else if (event.key === 'Home') {
    nextIdx = 0;
  } else if (event.key === 'End') {
    nextIdx = tabs.length - 1;
  }
  if (nextIdx >= 0) {
    event.preventDefault();
    activeTab.value = tabs[nextIdx]!;
    const parent = (event.currentTarget as HTMLElement | null)?.parentElement;
    const buttons = parent?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    buttons?.[nextIdx]?.focus();
  }
}

onBeforeUnmount(() => {
  draggingOutput.value = false;
  cleanupOutputDragListeners();
});

defineExpose({ jumpToDiagnostic });
</script>

<template>
  <section class="playground-pane" data-testid="playground-pane">
    <div class="toolbar">
      <div class="tabs" role="tablist" aria-label="Вкладки редактора">
        <button
          type="button"
          role="tab"
          class="tab-btn"
          :class="{ active: activeTab === 'aoc' }"
          :aria-selected="activeTab === 'aoc'"
          :tabindex="activeTab === 'aoc' ? 0 : -1"
          data-testid="tab-aoc"
          @click="activeTab = 'aoc'"
          @keydown="onEditorTabKeyDown"
        >
          {{ blockName }}.aoc
        </button>
        <button
          type="button"
          role="tab"
          class="tab-btn"
          :class="{ active: activeTab === 'rust' }"
          :aria-selected="activeTab === 'rust'"
          :tabindex="activeTab === 'rust' ? 0 : -1"
          data-testid="tab-rust"
          @click="activeTab = 'rust'"
          @keydown="onEditorTabKeyDown"
        >
          generated.rs
        </button>
      </div>

      <div class="run-controls">
        <span
          class="lint-pill"
          :class="lintOk ? 'lint-ok' : 'lint-err'"
          data-testid="lint-status"
        >
          {{ lintOk ? '✓ Типы ОК' : `✕ Ошибок: ${diagnostics.length}` }}
        </span>
        <span
          v-if="warnings.length > 0"
          class="lint-pill lint-warn"
          data-testid="warnings-status"
        >
          ⚠ Предупр.: {{ warnings.length }}
        </span>

        <button
          v-if="!isRunning"
          type="button"
          class="btn-primary"
          data-testid="run-examples-btn"
          :disabled="!wasmReady"
          title="Запустить все примеры (⌘/Ctrl + Enter)"
          @click="emit('runExamples')"
        >
          ▶ Примеры
        </button>

        <button
          v-if="!isRunning"
          type="button"
          class="btn-gold"
          data-testid="run-personal-btn"
          :disabled="!wasmReady"
          title="Запустить на личном input.txt (⌘/Ctrl + Shift + Enter)"
          @click="emit('runPersonal')"
        >
          ⚡ Мой ввод
        </button>

        <button
          v-if="isRunning"
          type="button"
          class="btn-danger"
          data-testid="kill-run-btn"
          @click="emit('killRun')"
        >
          ⏹ Стоп
        </button>

        <button
          type="button"
          class="btn-expand"
          :class="{ 'is-active': expanded }"
          data-testid="toggle-editor-expand-btn"
          :aria-pressed="expanded"
          :title="
            expanded
              ? 'Вернуть левый и правый сайдбары'
              : 'Развернуть редактор на всё окно (скрыть левый и правый сайдбары)'
          "
          @click="emit('toggleExpand')"
        >
          <svg
            v-if="!expanded"
            width="14"
            height="14"
            viewBox="0 0 14 14"
            fill="none"
            aria-hidden="true"
          >
            <path
              d="M8.75 2.25H11.75V5.25M5.25 11.75H2.25V8.75M11.5 2.5L8 6M2.5 11.5L6 8"
              stroke="currentColor"
              stroke-width="1.5"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </svg>
          <svg
            v-else
            width="14"
            height="14"
            viewBox="0 0 14 14"
            fill="none"
            aria-hidden="true"
          >
            <path
              d="M9.5 6.5H6.5V3.5M4.5 7.5H7.5V10.5M6.75 6.25L11.5 1.5M7.25 7.75L2.5 12.5"
              stroke="currentColor"
              stroke-width="1.5"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </svg>
          <span>{{ expanded ? 'Свернуть' : 'На всё окно' }}</span>
        </button>
      </div>
    </div>

    <div
      ref="splitHost"
      class="playground-split-host"
      :class="{ 'is-dragging': draggingOutput }"
      data-testid="playground-split-host"
    >
      <div
        class="editor-slot"
        :class="hasOutputPanel && !outputCollapsed ? 'slot-split' : 'slot-fill'"
        :style="
          hasOutputPanel && !outputCollapsed
            ? { flexBasis: `${100 - outputSplitPct}%` }
            : undefined
        "
        data-testid="playground-editor-slot"
      >
        <div class="editor-area">
          <CodeEditor
            v-show="activeTab === 'aoc'"
            ref="editor"
            :model-value="code"
            :theme="theme"
            :diagnostics="diagnostics"
            :warnings="warnings"
            :symbols="symbols"
            aria-label="Редактор решения на языке aoc-lang"
            @update:model-value="emit('update:code', $event)"
            @run-examples="emit('runExamples')"
            @run-personal="emit('runPersonal')"
          />

          <CodeEditor
            v-if="activeTab === 'rust'"
            :model-value="generatedRust || '// Скомпилируйте программу, чтобы увидеть сгенерированный Rust.'"
            :theme="theme"
            :read-only="true"
            aria-label="Сгенерированный код на Rust"
          />
        </div>

        <div v-if="diagnostics.length > 0 || warnings.length > 0" class="diag-tray" data-testid="diagnostics-tray">
          <button
            v-for="(diag, idx) in diagnostics"
            :key="`err-${idx}`"
            type="button"
            class="diag-row"
            @click="jumpToDiagnostic(diag.line)"
          >
            <span class="diag-loc">
              Строка {{ diag.line }}<template v-if="diag.col">:{{ diag.col }}</template>
            </span>
            <span class="diag-msg">{{ diag.message }}</span>
          </button>
          <button
            v-for="(warn, idx) in warnings"
            :key="`warn-${idx}`"
            type="button"
            class="diag-row diag-row-warn"
            data-testid="warning-row"
            @click="jumpToDiagnostic(warn.line)"
          >
            <span class="diag-loc diag-loc-warn">
              ⚠ Строка {{ warn.line }}<template v-if="warn.col">:{{ warn.col }}</template>
            </span>
            <span class="diag-msg">{{ warn.message }}</span>
          </button>
        </div>
      </div>

      <div
        v-if="hasOutputPanel && !outputCollapsed"
        class="output-sash"
        :class="{ 'is-dragging': draggingOutput }"
        role="separator"
        tabindex="0"
        aria-orientation="horizontal"
        aria-label="Изменить высоту панели вывода примера"
        :aria-valuenow="Math.round(outputSplitPct)"
        :aria-valuemin="MIN_EXAMPLE_OUTPUT_SPLIT_PCT"
        :aria-valuemax="MAX_EXAMPLE_OUTPUT_SPLIT_PCT"
        data-testid="example-output-resizer"
        @pointerdown="startOutputDrag"
        @dblclick="resetOutputSplit"
        @keydown="onOutputResizerKeyDown"
      />

      <ExampleOutputPane
        v-if="hasOutputPanel && inspectedTestCase"
        class="output-slot"
        :class="outputCollapsed ? 'slot-collapsed' : 'slot-split'"
        :style="!outputCollapsed ? { flexBasis: `${outputSplitPct}%` } : undefined"
        :test-case="inspectedTestCase"
        :result="inspectedResult"
        :is-running="isRunning"
        :is-case-running="activeRunningCaseId === inspectedTestCase.id"
        :wasm-ready="wasmReady"
        :diagnostics="diagnostics"
        :collapsed="outputCollapsed"
        @toggle-collapse="emit('toggleOutputCollapse')"
        @close="emit('closeOutput')"
        @rerun="emit('rerunInspected')"
        @jump-to-line="jumpToDiagnostic($event)"
      />
    </div>
  </section>
</template>

<style scoped>
.playground-pane {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  background: var(--bg-code);
}

.toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.45rem 0.75rem;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-subtle);
  flex-wrap: wrap;
}

.tabs {
  display: inline-flex;
  gap: 0.25rem;
}

.tab-btn {
  padding: 0.26rem 0.65rem;
  border-radius: var(--radius-sm);
  border: 1px solid transparent;
  background: transparent;
  color: var(--text-muted);
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 600;
  cursor: pointer;
}

.tab-btn.active {
  background: var(--bg-elevated);
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.run-controls {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
}

.lint-pill {
  font-size: var(--fs-meta);
  font-weight: 600;
  padding: 0.2rem 0.55rem;
  border-radius: 999px;
}

.lint-ok {
  background: var(--accent-emerald-soft);
  color: var(--accent-emerald);
}

.lint-err {
  background: var(--accent-danger-soft);
  color: var(--accent-danger);
}

.lint-warn {
  background: var(--accent-amber-soft);
  color: var(--accent-amber);
}

.btn-primary,
.btn-gold,
.btn-danger {
  padding: 0.3rem 0.75rem;
  border-radius: var(--radius-sm);
  border: 1px solid transparent;
  font-size: var(--fs-meta);
  font-weight: 700;
  cursor: pointer;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.btn-primary {
  background: var(--btn-emerald-bg);
  border-color: var(--btn-emerald-bg);
  color: var(--btn-on-accent);
}

.btn-primary:hover:not(:disabled) {
  background: var(--btn-emerald-hover);
  border-color: var(--btn-emerald-hover);
  color: var(--btn-on-accent);
}

.btn-primary:disabled,
.btn-gold:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.btn-gold {
  background: var(--accent-gold-soft);
  border-color: var(--accent-gold);
  color: var(--accent-gold);
}

.btn-gold:hover:not(:disabled) {
  background: var(--btn-gold-solid);
  border-color: var(--btn-gold-solid);
  color: var(--btn-on-accent);
}

.btn-danger {
  background: var(--btn-danger-bg);
  border-color: var(--btn-danger-bg);
  color: var(--btn-on-accent);
}

.btn-danger:hover {
  background: var(--btn-danger-hover);
  border-color: var(--btn-danger-hover);
  color: var(--btn-on-accent);
}

.btn-expand {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  padding: 0.3rem 0.65rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: var(--fs-meta);
  font-weight: 600;
  cursor: pointer;
  white-space: nowrap;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.btn-expand:hover {
  background: var(--bg-hover);
  border-color: var(--accent-emerald);
}

.btn-expand.is-active {
  background: var(--accent-emerald-soft);
  border-color: var(--accent-emerald);
  color: var(--accent-emerald);
}

.playground-split-host {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.playground-split-host.is-dragging {
  user-select: none;
  cursor: row-resize;
}

.editor-slot {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}

.slot-fill {
  flex: 1 1 0;
  min-height: 0;
}

.editor-slot.slot-split,
.output-slot.slot-split {
  flex-grow: 1;
  flex-shrink: 1;
  min-height: 96px;
}

.output-slot.slot-collapsed {
  flex: 0 0 auto;
}

.output-sash {
  height: 7px;
  flex: 0 0 7px;
  cursor: row-resize;
  touch-action: none;
  background: var(--border-subtle);
  position: relative;
  z-index: 4;
  display: flex;
  align-items: center;
  justify-content: center;
  transition: background-color 120ms ease;
}

.output-sash::before {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  top: -4px;
  bottom: -4px;
}

.output-sash::after {
  content: '';
  width: 36px;
  height: 3px;
  border-radius: 999px;
  background: var(--border-strong);
  transition: background-color 120ms ease, width 120ms ease;
}

.output-sash:hover,
.output-sash:focus-visible,
.output-sash.is-dragging {
  background: var(--accent-emerald);
}

.output-sash:hover::after,
.output-sash:focus-visible::after,
.output-sash.is-dragging::after {
  background: var(--btn-on-accent);
  width: 48px;
}

.editor-area {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
}

.diag-tray {
  max-height: 120px;
  overflow-y: auto;
  border-top: 1px solid var(--accent-danger);
  background: var(--accent-danger-soft);
  display: flex;
  flex-direction: column;
}

.diag-row {
  display: flex;
  align-items: baseline;
  gap: 0.6rem;
  padding: 0.38rem 0.75rem;
  border: none;
  border-bottom: 1px solid rgba(248, 113, 113, 0.22);
  background: transparent;
  text-align: left;
  cursor: pointer;
}

.diag-row:hover {
  background: rgba(248, 113, 113, 0.12);
}

.diag-row-warn {
  background: var(--accent-amber-soft);
  border-bottom-color: rgba(251, 191, 36, 0.25);
}

.diag-row-warn:hover {
  background: rgba(251, 191, 36, 0.2);
}

.diag-loc {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 700;
  color: var(--accent-danger);
  white-space: nowrap;
}

.diag-loc-warn {
  color: var(--accent-amber);
}

.diag-msg {
  font-size: var(--fs-ui);
  color: var(--text-primary);
}
</style>
