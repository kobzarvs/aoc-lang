<script setup lang="ts">
import { ref, useTemplateRef, watch } from 'vue';
import type { WasmDiagnostic, WasmSymbolInfo } from '@/core/domain/schemas';
import CodeEditor from '@/editor/CodeEditor.vue';

const props = withDefaults(
  defineProps<{
    code: string;
    generatedRust: string;
    blockName: string;
    theme: 'dark' | 'light';
    diagnostics: WasmDiagnostic[];
    symbols: WasmSymbolInfo[];
    lintOk: boolean;
    isRunning: boolean;
    wasmReady: boolean;
    expanded?: boolean;
  }>(),
  {
    expanded: false,
  },
);

const emit = defineEmits<{
  'update:code': [value: string];
  runExamples: [];
  runPersonal: [];
  killRun: [];
  openGeneratedRust: [];
  toggleExpand: [];
}>();

const activeTab = ref<'aoc' | 'rust'>('aoc');
const editorRef = useTemplateRef<InstanceType<typeof CodeEditor>>('editor');

watch(activeTab, (tab) => {
  if (tab === 'rust') {
    emit('openGeneratedRust');
  }
});

function jumpToDiagnostic(line: number): void {
  activeTab.value = 'aoc';
  editorRef.value?.jumpToLine(line);
}

defineExpose({ jumpToDiagnostic });
</script>

<template>
  <section class="playground-pane" data-testid="playground-pane">
    <div class="toolbar">
      <div class="tabs" role="tablist">
        <button
          type="button"
          class="tab-btn"
          :class="{ active: activeTab === 'aoc' }"
          data-testid="tab-aoc"
          @click="activeTab = 'aoc'"
        >
          {{ blockName }}.aoc
        </button>
        <button
          type="button"
          class="tab-btn"
          :class="{ active: activeTab === 'rust' }"
          data-testid="tab-rust"
          @click="activeTab = 'rust'"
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

    <div class="editor-area">
      <CodeEditor
        v-show="activeTab === 'aoc'"
        ref="editor"
        :model-value="code"
        :theme="theme"
        :diagnostics="diagnostics"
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

    <div v-if="diagnostics.length > 0" class="diag-tray" data-testid="diagnostics-tray">
      <button
        v-for="(diag, idx) in diagnostics"
        :key="idx"
        type="button"
        class="diag-row"
        @click="jumpToDiagnostic(diag.line)"
      >
        <span class="diag-loc">
          Строка {{ diag.line }}<template v-if="diag.col">:{{ diag.col }}</template>
        </span>
        <span class="diag-msg">{{ diag.message }}</span>
      </button>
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

.diag-loc {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 700;
  color: var(--accent-danger);
  white-space: nowrap;
}

.diag-msg {
  font-size: var(--fs-ui);
  color: var(--text-primary);
}
</style>
