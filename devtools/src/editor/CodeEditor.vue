<script setup lang="ts">
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, indentUnit } from '@codemirror/language';
import { lintGutter, setDiagnostics, type Diagnostic as CmDiagnostic } from '@codemirror/lint';
import { highlightSelectionMatches, searchKeymap } from '@codemirror/search';
import { Compartment, EditorState } from '@codemirror/state';
import {
  EditorView,
  drawSelection,
  highlightActiveLine,
  highlightActiveLineGutter,
  keymap,
  lineNumbers,
} from '@codemirror/view';
import { onBeforeUnmount, onMounted, shallowRef, useTemplateRef, watch } from 'vue';
import type { CompileProfile, WasmDiagnostic, WasmSymbolInfo } from '@/core/domain/schemas';
import { createAoclangCompletion } from './aoclangCompletion';
import { createAoclangHover } from './aoclangHover';
import { aoclangLanguage } from './aoclangLanguage';
import { createAoclangTheme } from './aoclangTheme';

const props = withDefaults(
  defineProps<{
    modelValue: string;
    theme: 'dark' | 'light';
    readOnly?: boolean;
    diagnostics?: WasmDiagnostic[];
    warnings?: WasmDiagnostic[];
    symbols?: WasmSymbolInfo[];
    profile?: CompileProfile;
    ariaLabel?: string;
  }>(),
  {
    readOnly: false,
    diagnostics: () => [],
    warnings: () => [],
    symbols: () => [],
    profile: 'aoc',
    ariaLabel: 'Редактор кода aoc-lang',
  },
);

const emit = defineEmits<{
  'update:modelValue': [value: string];
  runExamples: [];
  runPersonal: [];
}>();

const hostEl = useTemplateRef<HTMLDivElement>('host');
// CRITICAL Vue 3 best practice: NEVER wrap EditorView in deep ref()
const viewRef = shallowRef<EditorView | null>(null);

const themeCompartment = new Compartment();
const readOnlyCompartment = new Compartment();

function applyDiagnostics(
  view: EditorView,
  errors: WasmDiagnostic[],
  warnings: WasmDiagnostic[],
): void {
  const doc = view.state.doc;
  const toCm = (d: WasmDiagnostic, severity: 'error' | 'warning'): CmDiagnostic => {
    const lineNo = Math.min(Math.max(1, d.line || 1), doc.lines);
    const line = doc.line(lineNo);
    const colOffset = d.col && d.col > 0 ? Math.min(d.col - 1, line.length) : 0;
    const from = line.from + colOffset;
    const to = Math.min(line.to, Math.max(from + 1, line.to));
    return {
      from,
      to,
      severity,
      message: d.message,
      source: d.stage ? `aoc-lang (${d.stage})` : 'aoc-lang',
    };
  };
  const cmItems: CmDiagnostic[] = [
    ...errors.map((d) => toCm(d, 'error')),
    ...warnings.map((d) => toCm(d, 'warning')),
  ];
  view.dispatch(setDiagnostics(view.state, cmItems));
}

onMounted(() => {
  if (!hostEl.value) return;

  const state = EditorState.create({
    doc: props.modelValue,
    extensions: [
      lineNumbers(),
      highlightActiveLineGutter(),
      highlightActiveLine(),
      history(),
      drawSelection(),
      bracketMatching(),
      highlightSelectionMatches(),
      indentUnit.of('    '),
      aoclangLanguage,
      lintGutter(),
      createAoclangCompletion(() => props.symbols, () => props.profile),
      createAoclangHover(() => props.symbols, () => props.profile),
      themeCompartment.of(createAoclangTheme(props.theme)),
      readOnlyCompartment.of([
        EditorState.readOnly.of(props.readOnly),
        EditorView.editable.of(!props.readOnly),
      ]),
      EditorView.contentAttributes.of({ 'aria-label': props.ariaLabel }),
      keymap.of([
        {
          key: 'Mod-Enter',
          run: () => {
            emit('runExamples');
            return true;
          },
        },
        {
          key: 'Mod-Shift-Enter',
          run: () => {
            emit('runPersonal');
            return true;
          },
        },
        indentWithTab,
        ...defaultKeymap,
        ...historyKeymap,
        ...searchKeymap,
      ]),
      EditorView.updateListener.of((update) => {
        if (update.docChanged) {
          emit('update:modelValue', update.state.doc.toString());
        }
      }),
    ],
  });

  const view = new EditorView({
    state,
    parent: hostEl.value,
  });
  viewRef.value = view;
  if (props.diagnostics.length > 0 || props.warnings.length > 0) {
    applyDiagnostics(view, props.diagnostics, props.warnings);
  }
});

watch(
  () => props.modelValue,
  (next) => {
    const view = viewRef.value;
    if (!view) return;
    const current = view.state.doc.toString();
    if (current !== next) {
      view.dispatch({
        changes: { from: 0, to: current.length, insert: next },
      });
    }
  },
);

watch(
  () => props.theme,
  (nextTheme) => {
    const view = viewRef.value;
    if (!view) return;
    view.dispatch({
      effects: themeCompartment.reconfigure(createAoclangTheme(nextTheme)),
    });
  },
);

watch(
  () => props.readOnly,
  (isReadOnly) => {
    const view = viewRef.value;
    if (!view) return;
    view.dispatch({
      effects: readOnlyCompartment.reconfigure([
        EditorState.readOnly.of(isReadOnly),
        EditorView.editable.of(!isReadOnly),
      ]),
    });
  },
);

watch(
  () => [props.diagnostics, props.warnings] as const,
  ([nextDiags, nextWarnings]) => {
    const view = viewRef.value;
    if (!view) return;
    applyDiagnostics(view, nextDiags, nextWarnings);
  },
  { deep: true },
);

function jumpToLine(lineNo: number): void {
  const view = viewRef.value;
  if (!view) return;
  const clamped = Math.min(Math.max(1, lineNo), view.state.doc.lines);
  const line = view.state.doc.line(clamped);
  view.dispatch({
    selection: { anchor: line.from },
    effects: EditorView.scrollIntoView(line.from, { y: 'center' }),
  });
  view.focus();
}

defineExpose({ jumpToLine });

onBeforeUnmount(() => {
  viewRef.value?.destroy();
  viewRef.value = null;
});
</script>

<template>
  <div ref="host" class="editor-host" data-testid="code-editor" />
</template>

<style scoped>
.editor-host {
  height: 100%;
  width: 100%;
  min-height: 0;
  overflow: hidden;
}
</style>
