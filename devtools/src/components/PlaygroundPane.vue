<script setup lang="ts">
import { normalizeDiagFilePath } from '../../../shared/vfs';
import {
  computed,
  inject,
  nextTick,
  onBeforeUnmount,
  ref,
  useTemplateRef,
  watch,
} from 'vue';
import {
  DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT,
  MAX_EXAMPLE_OUTPUT_SPLIT_PCT,
  MIN_EXAMPLE_OUTPUT_SPLIT_PCT,
  PERSONAL_INPUT_TARGET_ID,
  STUDIO_VIS_BRIDGE_KEY,
  type StudioBottomTab,
} from '@/composables/useStudioState';
import type {
  CaseExecutionResult,
  CompileProfile,
  ProjectFilesMap,
  TestCase,
  VisTrace,
  WasmDiagnostic,
  WasmSymbolInfo,
} from '@/core/domain/schemas';
import CodeEditor from '@/editor/CodeEditor.vue';
import ExampleOutputPane from './ExampleOutputPane.vue';
import VisStagePane from './vis/VisStagePane.vue';

const props = withDefaults(
  defineProps<{
    code: string;
    generatedRust: string;
    blockName: string;
    dayKey?: string;
    profile?: CompileProfile;
    projectFiles?: ProjectFilesMap;
    activeFile?: string | null;
    theme: 'dark' | 'light';
    diagnostics: WasmDiagnostic[];
    warnings?: WasmDiagnostic[];
    symbols: WasmSymbolInfo[];
    lintOk: boolean;
    isRunning: boolean;
    wasmReady: boolean;
    expanded?: boolean;
    inspectedTargetId?: string | null;
    inspectedTestCase?: TestCase | null;
    inspectedResult?: CaseExecutionResult | null;
    personalResult?: CaseExecutionResult | null;
    activeRunningCaseId?: string | null;
    activeBottomTab?: StudioBottomTab;
    visMaximized?: boolean;
    outputCollapsed?: boolean;
    outputSplitPct?: number;
  }>(),
  {
    profile: 'aoc',
    projectFiles: () => ({}),
    activeFile: null,
    warnings: () => [],
    expanded: false,
    inspectedTargetId: undefined,
    inspectedTestCase: null,
    inspectedResult: null,
    personalResult: null,
    activeRunningCaseId: null,
    activeBottomTab: undefined,
    visMaximized: undefined,
    outputCollapsed: false,
    outputSplitPct: DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT,
  },
);

const emit = defineEmits<{
  'update:code': [value: string];
  'update:profile': [profile: CompileProfile];
  'update:activeFile': [file: string | null];
  'update:activeBottomTab': [tab: StudioBottomTab];
  'update:visMaximized': [maximized: boolean];
  addProjectFile: [filename: string];
  updateProjectFile: [filename: string, content: string];
  removeProjectFile: [filename: string];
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
const creatingModule = ref(false);
const newModuleName = ref('');
const editorRef = useTemplateRef<InstanceType<typeof CodeEditor>>('editor');
const splitHostRef = useTemplateRef<HTMLDivElement>('splitHost');
const draggingOutput = ref(false);

const sortedProjectFileNames = computed(() => Object.keys(props.projectFiles ?? {}).sort());
const editorDocumentCode = computed(() => {
  if (props.activeFile && props.projectFiles && props.activeFile in props.projectFiles) {
    return props.projectFiles[props.activeFile] ?? '';
  }
  return props.code;
});

watch(
  [() => props.dayKey ?? props.blockName, sortedProjectFileNames],
  ([day, files], [oldDay, oldFiles]) => {
    if (day !== oldDay) return;
    for (const name of oldFiles) {
      if (!files.includes(name)) editorRef.value?.forgetDocument?.(day + '/' + name);
    }
  },
  { flush: 'post' },
);

function diagnosticBelongsToActiveFile(diag: WasmDiagnostic): boolean {
  const normDiagFile = normalizeDiagFilePath(diag.file);
  if (props.activeFile && props.projectFiles && props.activeFile in props.projectFiles) {
    return normDiagFile === normalizeDiagFilePath(props.activeFile);
  }
  if (!normDiagFile) return true;
  return (
    normDiagFile === 'main.aoc' ||
    normDiagFile === 'solution.aoc' ||
    normDiagFile === `${props.blockName}.aoc`
  );
}

const activeFileDiagnostics = computed(() =>
  props.diagnostics.filter((d) => diagnosticBelongsToActiveFile(d)),
);
const activeFileWarnings = computed(() =>
  (props.warnings ?? []).filter((w) => diagnosticBelongsToActiveFile(w)),
);

function onEditorCodeUpdate(nextVal: string): void {
  if (props.activeFile && props.projectFiles && props.activeFile in props.projectFiles) {
    emit('updateProjectFile', props.activeFile, nextVal);
  } else {
    emit('update:code', nextVal);
  }
}

function selectMainAocTab(): void {
  activeTab.value = 'aoc';
  emit('update:activeFile', null);
}

function selectVfsModuleTab(fileName: string): void {
  activeTab.value = 'aoc';
  emit('update:activeFile', fileName);
}

function submitNewModule(): void {
  const name = newModuleName.value.trim();
  if (!name) return;
  emit('addProjectFile', name);
  newModuleName.value = '';
  creatingModule.value = false;
  activeTab.value = 'aoc';
}

function cancelNewModule(): void {
  newModuleName.value = '';
  creatingModule.value = false;
}

let dragStartY = 0;
let dragStartPct = DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT;
let lastDraggedPct = DEFAULT_EXAMPLE_OUTPUT_SPLIT_PCT;
let didDragMove = false;
let activePointerId: number | null = null;
let activeSashEl: HTMLElement | null = null;

const visBridge = inject(STUDIO_VIS_BRIDGE_KEY, null);
const localBottomTab = ref<StudioBottomTab>('output');
const localVisMaximized = ref(false);

const resolvedTargetId = computed<string | null>(() => {
  if (props.inspectedTargetId !== undefined) return props.inspectedTargetId;
  if (visBridge) return visBridge.inspectedTargetId.value;
  return props.inspectedTestCase?.id ?? null;
});

const resolvedInspectedResult = computed<CaseExecutionResult | null>(() => {
  if (props.inspectedResult) return props.inspectedResult;
  if (resolvedTargetId.value === PERSONAL_INPUT_TARGET_ID) {
    return props.personalResult ?? visBridge?.personalResult.value ?? null;
  }
  return null;
});

const resolvedTestCase = computed<TestCase | null>(() => {
  if (props.inspectedTestCase) return props.inspectedTestCase;
  if (resolvedTargetId.value === PERSONAL_INPUT_TARGET_ID) {
    return {
      id: PERSONAL_INPUT_TARGET_ID,
      part: 1,
      label: '⚡ Мой input.txt',
      input: '',
      expectedAnswer: '',
      confidence: 'custom',
      source: 'custom',
      contextSnippet: 'Личный ввод Advent of Code',
    };
  }
  return null;
});

const activeVisTrace = computed<VisTrace | null>(() => {
  const v = resolvedInspectedResult.value?.vis;
  return v && v.scenes.length > 0 ? v : null;
});

const effectiveBottomTab = computed<StudioBottomTab>(() => {
  const raw =
    props.activeBottomTab ??
    visBridge?.activeBottomTab.value ??
    localBottomTab.value;
  if (raw === 'vis' && !activeVisTrace.value) {
    return 'output';
  }
  return raw;
});

const isVisMaximized = computed<boolean>(() => {
  const raw =
    props.visMaximized ??
    visBridge?.visMaximized.value ??
    localVisMaximized.value;
  return (
    Boolean(raw) &&
    effectiveBottomTab.value === 'vis' &&
    activeVisTrace.value !== null &&
    !props.outputCollapsed
  );
});

function selectBottomTab(tab: StudioBottomTab): void {
  const wasCollapsed = props.outputCollapsed;
  localBottomTab.value = tab;
  visBridge?.setActiveBottomTab(tab);
  emit('update:activeBottomTab', tab);
  if (wasCollapsed && !visBridge) {
    emit('toggleOutputCollapse');
  }
}

function updateVisMaximized(next: boolean): void {
  localVisMaximized.value = next;
  visBridge?.setVisMaximized(next);
  emit('update:visMaximized', next);
}

watch(
  () => resolvedInspectedResult.value?.vis,
  (nextVis, prevVis) => {
    if (nextVis && nextVis.scenes.length > 0 && nextVis !== prevVis) {
      localBottomTab.value = 'vis';
    }
  },
  { immediate: true },
);

const hasOutputPanel = computed(
  () => resolvedTestCase.value !== null || activeVisTrace.value !== null,
);

let rustRefreshTimer: number | undefined;

function requestGeneratedRust(immediate = false): void {
  window.clearTimeout(rustRefreshTimer);
  if (activeTab.value !== 'rust' || !props.wasmReady) return;
  if (immediate) {
    emit('openGeneratedRust');
    return;
  }
  rustRefreshTimer = window.setTimeout(() => {
    if (activeTab.value === 'rust' && props.wasmReady) {
      emit('openGeneratedRust');
    }
  }, 120);
}

watch(activeTab, (tab) => {
  if (tab === 'rust') {
    requestGeneratedRust(true);
  } else {
    window.clearTimeout(rustRefreshTimer);
  }
});

watch(
  () => props.wasmReady,
  (ready) => {
    if (ready && activeTab.value === 'rust' && !props.generatedRust) {
      requestGeneratedRust(true);
    }
  },
);

watch(
  [() => props.dayKey, () => props.profile, () => props.code, () => props.projectFiles],
  () => {
    if (activeTab.value === 'rust' && props.wasmReady) {
      requestGeneratedRust(false);
    }
  },
  { deep: true },
);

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

async function jumpToDiagnostic(line: number, file?: string): Promise<void> {
  activeTab.value = 'aoc';
  if (file && props.projectFiles) {
    const normTarget = normalizeDiagFilePath(file);
    const matchedKey = Object.keys(props.projectFiles).find(
      (k) => normalizeDiagFilePath(k) === normTarget,
    );
    if (matchedKey) {
      emit('update:activeFile', matchedKey);
    } else if (
      normTarget === 'main.aoc' ||
      normTarget === 'solution.aoc' ||
      normTarget === `${props.blockName}.aoc`
    ) {
      emit('update:activeFile', null);
    }
  }
  await nextTick();
  editorRef.value?.jumpToLine(line);
}

type EditorTabTarget = { kind: 'aoc' } | { kind: 'vfs'; file: string } | { kind: 'rust' };

const editorTabOrder = computed<EditorTabTarget[]>(() => [
  { kind: 'aoc' },
  ...sortedProjectFileNames.value.map((file): EditorTabTarget => ({ kind: 'vfs', file })),
  { kind: 'rust' },
]);

function getActiveEditorTabIndex(tabs: readonly EditorTabTarget[]): number {
  if (activeTab.value === 'rust') {
    return tabs.length - 1;
  }
  if (props.activeFile) {
    const idx = tabs.findIndex((t) => t.kind === 'vfs' && t.file === props.activeFile);
    if (idx >= 0) return idx;
  }
  return 0;
}

function onEditorTabKeyDown(event: KeyboardEvent): void {
  const tabs = editorTabOrder.value;
  if (tabs.length === 0) return;
  const curIdx = getActiveEditorTabIndex(tabs);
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
    const target = tabs[nextIdx]!;
    if (target.kind === 'aoc') {
      selectMainAocTab();
    } else if (target.kind === 'vfs') {
      selectVfsModuleTab(target.file);
    } else {
      activeTab.value = 'rust';
    }
    const tablist = (event.currentTarget as HTMLElement | null)?.closest('[role="tablist"]');
    const buttons = tablist?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    buttons?.[nextIdx]?.focus();
  }
}

onBeforeUnmount(() => {
  window.clearTimeout(rustRefreshTimer);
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
          :class="{ active: activeTab === 'aoc' && !activeFile }"
          :aria-selected="activeTab === 'aoc' && !activeFile"
          :tabindex="activeTab === 'aoc' && !activeFile ? 0 : -1"
          data-testid="tab-aoc"
          @click="selectMainAocTab"
          @keydown="onEditorTabKeyDown"
        >
          {{ blockName }}.aoc
        </button>
        <div
          v-for="fname in sortedProjectFileNames"
          :key="fname"
          class="tab-vfs-wrap"
        >
          <button
            type="button"
            role="tab"
            class="tab-btn tab-vfs-btn"
            :class="{ active: activeTab === 'aoc' && activeFile === fname }"
            :aria-selected="activeTab === 'aoc' && activeFile === fname"
            :tabindex="activeTab === 'aoc' && activeFile === fname ? 0 : -1"
            :data-testid="`tab-vfs-${fname}`"
            @click="selectVfsModuleTab(fname)"
            @keydown="onEditorTabKeyDown"
          >
            {{ fname }}
          </button>
          <button
            type="button"
            class="tab-close-btn"
            :data-testid="`close-vfs-${fname}`"
            :aria-label="`Удалить модуль ${fname}`"
            title="Удалить модуль"
            @click.stop="emit('removeProjectFile', fname)"
          >
            ×
          </button>
        </div>
        <div v-if="creatingModule" class="new-module-form">
          <input
            v-model="newModuleName"
            type="text"
            class="new-module-input"
            placeholder="helper.aoc"
            aria-label="Имя нового модуля"
            data-testid="new-vfs-filename-input"
            @keydown.enter.prevent="submitNewModule"
            @keydown.escape.prevent="cancelNewModule"
          />
          <button
            type="button"
            class="tab-add-btn"
            data-testid="confirm-vfs-file-btn"
            @click="submitNewModule"
          >
            ОК
          </button>
          <button
            type="button"
            class="tab-close-btn"
            aria-label="Отменить создание модуля"
            @click="cancelNewModule"
          >
            ×
          </button>
        </div>
        <button
          v-else
          type="button"
          class="tab-add-btn"
          data-testid="add-vfs-file-btn"
          title="Добавить локальный модуль для import ./имя"
          @click="creatingModule = true"
        >
          + Модуль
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
        <select
          class="profile-select"
          data-testid="profile-select"
          aria-label="Профиль компиляции"
          :value="profile"
          @change="emit('update:profile', ($event.target as HTMLSelectElement).value as CompileProfile)"
        >
          <option value="aoc">Профиль: AoC</option>
          <option value="core">Профиль: Core</option>
        </select>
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
        v-show="!isVisMaximized"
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
            :document-key="(dayKey ?? blockName) + '/' + (activeFile ?? '')"
            :model-value="editorDocumentCode"
            :theme="theme"
            :diagnostics="activeFileDiagnostics"
            :warnings="activeFileWarnings"
            :symbols="symbols"
            :profile="profile"
            aria-label="Редактор решения на языке aoc-lang"
            @update:model-value="onEditorCodeUpdate($event)"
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
            @click="jumpToDiagnostic(diag.line, diag.file)"
          >
            <span class="diag-loc">
              <template v-if="diag.file">{{ diag.file }} · </template>Строка {{ diag.line }}<template v-if="diag.col">:{{ diag.col }}</template>
            </span>
            <span class="diag-msg">{{ diag.message }}</span>
          </button>
          <button
            v-for="(warn, idx) in warnings"
            :key="`warn-${idx}`"
            type="button"
            class="diag-row diag-row-warn"
            data-testid="warning-row"
            @click="jumpToDiagnostic(warn.line, warn.file)"
          >
            <span class="diag-loc diag-loc-warn">
              ⚠ <template v-if="warn.file">{{ warn.file }} · </template>Строка {{ warn.line }}<template v-if="warn.col">:{{ warn.col }}</template>
            </span>
            <span class="diag-msg">{{ warn.message }}</span>
          </button>
        </div>
      </div>

      <div
        v-if="hasOutputPanel && !outputCollapsed && !isVisMaximized"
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

      <!-- Tabbed Bottom Dock when VisTrace is available: [ 📊 Визуализация | 📄 Вывод ] -->
      <div
        v-if="hasOutputPanel && activeVisTrace"
        class="bottom-dock-host output-slot"
        :class="[
          outputCollapsed
            ? 'slot-collapsed'
            : isVisMaximized
              ? 'slot-maximized'
              : 'slot-split',
        ]"
        :style="
          !outputCollapsed && !isVisMaximized
            ? { flexBasis: `${outputSplitPct}%` }
            : undefined
        "
        data-testid="bottom-vis-dock"
      >
        <div class="bottom-dock-tabbar" data-testid="bottom-dock-tabs">
          <div class="dock-tabs-left" role="tablist" aria-label="Режим нижней панели">
            <button
              type="button"
              role="tab"
              class="dock-tab-btn"
              :class="{ active: effectiveBottomTab === 'vis' }"
              :aria-selected="effectiveBottomTab === 'vis'"
              data-testid="bottom-tab-vis"
              @click="selectBottomTab('vis')"
            >
              📊 Визуализация
            </button>
            <button
              v-if="resolvedTestCase"
              type="button"
              role="tab"
              class="dock-tab-btn"
              :class="{ active: effectiveBottomTab === 'output' }"
              :aria-selected="effectiveBottomTab === 'output'"
              data-testid="bottom-tab-output"
              @click="selectBottomTab('output')"
            >
              📄 Вывод
            </button>
            <span v-if="resolvedTestCase" class="dock-target-label">
              {{ resolvedTestCase.label }}
            </span>
          </div>

          <div class="dock-tabs-right">
            <button
              v-if="!isVisMaximized"
              type="button"
              class="dock-icon-btn"
              :aria-expanded="!outputCollapsed"
              :title="outputCollapsed ? 'Развернуть нижнюю панель' : 'Свернуть нижнюю панель'"
              data-testid="toggle-bottom-dock"
              @click="emit('toggleOutputCollapse')"
            >
              {{ outputCollapsed ? '▴' : '▾' }}
            </button>
            <button
              type="button"
              class="dock-icon-btn dock-close-btn"
              aria-label="Закрыть нижнюю панель"
              title="Закрыть нижнюю панель"
              data-testid="close-bottom-dock"
              @click="
                updateVisMaximized(false);
                emit('closeOutput');
              "
            >
              ✕
            </button>
          </div>
        </div>

        <template v-if="!outputCollapsed">
          <VisStagePane
            v-if="effectiveBottomTab === 'vis'"
            :trace="activeVisTrace"
            :theme="theme"
            :maximized="isVisMaximized"
            :target-label="resolvedTestCase?.label ?? ''"
            @update:maximized="updateVisMaximized($event)"
          />
          <ExampleOutputPane
            v-else-if="resolvedTestCase"
            class="dock-inner-output"
            :style="{ flexBasis: `${outputSplitPct}%` }"
            :test-case="resolvedTestCase"
            :result="resolvedInspectedResult"
            :is-running="isRunning"
            :is-case-running="activeRunningCaseId === resolvedTestCase.id"
            :wasm-ready="wasmReady"
            :diagnostics="diagnostics"
            :collapsed="false"
            @toggle-collapse="emit('toggleOutputCollapse')"
            @close="emit('closeOutput')"
            @rerun="emit('rerunInspected')"
            @jump-to-line="(line, file) => jumpToDiagnostic(line, file)"
          />
        </template>
      </div>

      <ExampleOutputPane
        v-else-if="hasOutputPanel && resolvedTestCase"
        class="output-slot"
        :class="outputCollapsed ? 'slot-collapsed' : 'slot-split'"
        :style="!outputCollapsed ? { flexBasis: `${outputSplitPct}%` } : undefined"
        :test-case="resolvedTestCase"
        :result="resolvedInspectedResult"
        :is-running="isRunning"
        :is-case-running="activeRunningCaseId === resolvedTestCase.id"
        :wasm-ready="wasmReady"
        :diagnostics="diagnostics"
        :collapsed="outputCollapsed"
        @toggle-collapse="emit('toggleOutputCollapse')"
        @close="emit('closeOutput')"
        @rerun="emit('rerunInspected')"
        @jump-to-line="(line, file) => jumpToDiagnostic(line, file)"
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
  align-items: center;
  flex-wrap: wrap;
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

.tab-vfs-wrap {
  display: inline-flex;
  align-items: center;
  gap: 0.1rem;
}

.tab-vfs-btn {
  padding-right: 0.35rem;
}

.tab-close-btn,
.tab-add-btn {
  padding: 0.22rem 0.45rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: transparent;
  color: var(--text-muted);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  cursor: pointer;
  line-height: 1.1;
}

.tab-close-btn:hover,
.tab-add-btn:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
  border-color: var(--border-strong);
}

.new-module-form {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
}

.new-module-input {
  width: 8.5rem;
  padding: 0.2rem 0.45rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-family: var(--font-mono);
  font-size: max(0.75rem, var(--fs-meta));
}

.profile-select {
  padding: 0.24rem 0.55rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  cursor: pointer;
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

.output-slot.slot-maximized {
  flex: 1 1 100%;
  min-height: 0;
}

.bottom-dock-host {
  display: flex;
  flex-direction: column;
  min-height: 0;
  background: var(--bg-surface);
  overflow: hidden;
  border-top: 1px solid var(--border-subtle);
}

.bottom-dock-tabbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.28rem 0.6rem;
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.dock-tabs-left {
  display: inline-flex;
  align-items: center;
  gap: 0.32rem;
  min-width: 0;
  flex-wrap: wrap;
}

.dock-tab-btn {
  padding: 0.2rem 0.62rem;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-surface);
  color: var(--text-secondary);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  line-height: 1.25;
  cursor: pointer;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.dock-tab-btn:hover {
  background: var(--bg-hover);
  color: var(--text-primary);
}

.dock-tab-btn.active {
  background: #2563eb;
  border-color: #2563eb;
  color: #ffffff;
  font-weight: 700;
}

.dock-tab-btn.active:hover {
  background: #1d4ed8;
  border-color: #1d4ed8;
  color: #ffffff;
}

.dock-target-label {
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  margin-left: 0.2rem;
}

.dock-tabs-right {
  display: inline-flex;
  align-items: center;
  gap: 0.28rem;
  flex-shrink: 0;
}

.dock-icon-btn {
  padding: 0.14rem 0.45rem;
  border-radius: 4px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-surface);
  color: var(--text-secondary);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 700;
  line-height: 1.1;
  cursor: pointer;
}

.dock-icon-btn:hover {
  border-color: var(--border-strong);
  color: var(--text-primary);
}

.dock-close-btn:hover {
  border-color: var(--accent-danger);
  color: var(--accent-danger);
}

.dock-inner-output {
  flex: 1 1 auto;
  min-height: 0;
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
