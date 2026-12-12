<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import { HARNESS_CLIENT_KEY, usePort } from '@/di/keys';
import { useStudioState } from '@/composables/useStudioState';
import { useTheme } from '@/composables/useTheme';
import LeftSidebar from './LeftSidebar.vue';
import PlaygroundPane from './PlaygroundPane.vue';
import SplitPane from './SplitPane.vue';
import TestBenchPane from './TestBenchPane.vue';
import TopBar from './TopBar.vue';

const NARROW_BREAKPOINT_PX = 960;

const { preference: themePreference, resolvedTheme, toggleTheme } = useTheme();
const studio = useStudioState();
const harnessClient = usePort(HARNESS_CLIENT_KEY);

const scenarios = computed(() => harnessClient?.getScenarios() ?? []);
const activeScenarioId = ref<string | null>(harnessClient?.getScenarioId() ?? null);
const narrowTab = ref<'brief' | 'code' | 'tests'>('brief');
const editorExpanded = ref(false);
const isNarrow = ref(false);
const workspaceRef = useTemplateRef<HTMLElement>('workspace');
const widePlaygroundRef = useTemplateRef<InstanceType<typeof PlaygroundPane>>('widePlayground');
const narrowPlaygroundRef = useTemplateRef<InstanceType<typeof PlaygroundPane>>('narrowPlayground');

let resizeObserver: ResizeObserver | null = null;

function syncLayoutWidth(width: number): void {
  // In happy-dom unit tests layout width is 0; default to wide layout
  if (width <= 0) {
    isNarrow.value = false;
    return;
  }
  isNarrow.value = width < NARROW_BREAKPOINT_PX;
}

onMounted(() => {
  const el = workspaceRef.value;
  if (!el) return;
  syncLayoutWidth(el.getBoundingClientRect().width);
  if (typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (rect) {
        syncLayoutWidth(rect.width);
      }
    });
    resizeObserver.observe(el);
  }
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
  resizeObserver = null;
});

function onSelectScenario(id: string): void {
  if (!harnessClient) return;
  activeScenarioId.value = id;
  harnessClient.selectScenario(id);
}

watch(
  () => studio.snapshot.value,
  (snap) => {
    if (!harnessClient || !snap?.year || !snap?.day) return;
    const candidate = `${snap.year}-day${snap.day}`;
    if (scenarios.value.some((sc) => sc.id === candidate)) {
      activeScenarioId.value = candidate;
    }
  },
);

function onToggleEditorExpand(): void {
  editorExpanded.value = !editorExpanded.value;
  if (editorExpanded.value) {
    narrowTab.value = 'code';
  }
}

async function onJumpToLine(line: number): Promise<void> {
  narrowTab.value = 'code';
  await nextTick();
  widePlaygroundRef.value?.jumpToDiagnostic(line);
  narrowPlaygroundRef.value?.jumpToDiagnostic(line);
}

function onInsertTemplate(templateId: string): void {
  studio.insertTemplate(templateId);
  narrowTab.value = 'code';
}

function onRunSingleCase(caseId: string): void {
  narrowTab.value = 'code';
  void studio.runExampleSuite(caseId);
}

function onNarrowTabKeyDown(event: KeyboardEvent): void {
  const order: Array<'brief' | 'code' | 'tests'> = ['brief', 'code', 'tests'];
  const curIdx = order.indexOf(narrowTab.value);
  let nextIdx = -1;
  if (event.key === 'ArrowRight' || event.key === 'ArrowDown') {
    nextIdx = (curIdx + 1) % order.length;
  } else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') {
    nextIdx = (curIdx - 1 + order.length) % order.length;
  } else if (event.key === 'Home') {
    nextIdx = 0;
  } else if (event.key === 'End') {
    nextIdx = order.length - 1;
  }
  if (nextIdx >= 0) {
    event.preventDefault();
    narrowTab.value = order[nextIdx]!;
    const parent = (event.currentTarget as HTMLElement | null)?.parentElement;
    const tabs = parent?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    tabs?.[nextIdx]?.focus();
  }
}
</script>

<template>
  <div class="studio-shell" data-testid="studio-shell">
    <TopBar
      :snapshot="studio.snapshot.value"
      :available-years="studio.availableYears.value"
      :available-years-loading="studio.availableYearsLoading.value"
      :navigating-to-year="studio.navigatingToYear.value"
      :available-days="studio.availableDays.value"
      :available-days-loading="studio.availableDaysLoading.value"
      :navigating-to-day="studio.navigatingToDay.value"
      :block-name="studio.blockName.value"
      :theme="resolvedTheme"
      :theme-preference="themePreference"
      :wasm-ready="studio.wasmReady.value"
      :scenarios="scenarios"
      :active-scenario-id="activeScenarioId"
      @toggle-theme="toggleTheme"
      @copy-rust="studio.copyRustDayFile"
      @download-rust="studio.downloadRustDayFile"
      @refresh-page="studio.refreshSnapshot(true)"
      @select-scenario="onSelectScenario"
      @select-year="studio.selectYear"
      @select-day="studio.selectDay"
    />

    <div
      v-if="studio.wasmBootError.value || studio.pageError.value"
      class="error-banner"
      role="alert"
      data-testid="error-banner"
    >
      <span>{{ studio.wasmBootError.value ?? studio.pageError.value }}</span>
    </div>

    <div
      v-if="studio.saveError.value"
      class="error-banner save-error-banner"
      role="alert"
      data-testid="save-error-banner"
    >
      <span>{{ studio.saveError.value }}</span>
      <div class="save-error-actions">
        <button
          type="button"
          class="retry-save-btn"
          data-testid="retry-save-btn"
          @click="studio.retryCodeSave()"
        >
          Повторить сохранение
        </button>
        <button
          type="button"
          class="discard-save-btn"
          data-testid="discard-save-btn"
          @click="studio.discardUnsavedAndContinue()"
        >
          Продолжить без сохранения
        </button>
      </div>
    </div>

    <main ref="workspace" class="workspace-container">
      <!-- WIDE / DOCKED-BOTTOM LAYOUT (>= 960px container width) — mounts single CodeEditor -->
      <div v-if="!isNarrow" class="layout-wide" data-testid="layout-wide">
        <SplitPane
          :initial-ratios="studio.splitRatios.value"
          :center-expanded="editorExpanded"
          @update-ratios="(r, persist) => studio.setSplitRatios(r, persist)"
        >
          <template #left>
            <LeftSidebar
              :snapshot="studio.snapshot.value"
              :brief="studio.brief.value"
              :view-mode="studio.briefViewMode.value"
              :translation-progress="studio.translationProgress.value"
              :translated-blocks="studio.translatedBlocks.value"
              :translating="studio.translating.value"
              :input-shape="studio.inputShape.value"
              :recommendations="studio.recommendations.value"
              :expects-ascii-art="Boolean(studio.brief.value?.expectsAsciiArt)"
              :sections-open="studio.leftSectionsOpen.value"
              :split-pct="studio.leftSidebarSplitPct.value"
              @set-view-mode="studio.setBriefViewMode"
              @activate-translator="studio.activateBuiltInTranslator"
              @hover-block="studio.highlightBlock"
              @brief-copied="studio.notifyBriefCopied"
              @insert-template="onInsertTemplate"
              @toggle-section="studio.toggleLeftSection"
              @update-split-pct="(pct, persist) => studio.setLeftSidebarSplitPct(pct, persist)"
            />
          </template>

          <template #center>
            <PlaygroundPane
              ref="widePlayground"
              :code="studio.code.value"
              :profile="studio.profile.value"
              :project-files="studio.projectFiles.value"
              :day-key="studio.dayKey.value"
              :active-file="studio.activeFile.value"
              :generated-rust="studio.generatedRust.value"
              :block-name="studio.blockName.value"
              :theme="resolvedTheme"
              :diagnostics="studio.diagnostics.value"
              :warnings="studio.warnings.value"
              :symbols="studio.liveSymbols.value"
              :lint-ok="studio.lintOk.value"
              :is-running="studio.isRunning.value"
              :wasm-ready="studio.wasmReady.value"
              :expanded="editorExpanded"
              :inspected-test-case="studio.inspectedTestCase.value"
              :inspected-result="studio.inspectedCaseResult.value"
              :active-running-case-id="studio.activeRunningCaseId.value"
              :output-collapsed="studio.exampleOutputCollapsed.value"
              :output-split-pct="studio.exampleOutputSplitPct.value"
              @update:code="studio.code.value = $event"
              @update:profile="studio.setProfile($event)"
              @update:active-file="studio.setActiveFile($event)"
              @add-project-file="studio.addProjectFile($event)"
              @update-project-file="(name, content) => studio.updateProjectFile(name, content)"
              @remove-project-file="studio.removeProjectFile($event)"
              @run-examples="studio.runExampleSuite()"
              @run-personal="studio.runOnPersonalInput()"
              @kill-run="studio.killExecution()"
              @open-generated-rust="studio.refreshGeneratedRust()"
              @toggle-expand="onToggleEditorExpand"
              @toggle-output-collapse="studio.toggleExampleOutputCollapse()"
              @close-output="studio.closeExampleOutput()"
              @rerun-inspected="studio.rerunInspectedCase()"
              @update-output-split-pct="(pct, persist) => studio.setExampleOutputSplitPct(pct, persist)"
            />
          </template>

          <template #right>
            <TestBenchPane
              :snapshot="studio.snapshot.value"
              :test-cases="studio.allTestCases.value"
              :run-results="studio.runResults.value"
              :personal-result="studio.personalResult.value"
              :personal-input-loading="studio.personalInputLoading.value"
              :personal-input-error="studio.personalInputError.value"
              :active-running-case-id="studio.activeRunningCaseId.value"
              :inspected-case-id="studio.inspectedCaseId.value"
              :test-summary="studio.testSummary.value"
              :submitted-answers="studio.submittedAnswers.value"
              :submitting-part="studio.submittingPart.value"
              :last-submit-notice="studio.lastSubmitNotice.value"
              :modified-extracted-ids="studio.modifiedExtractedIds.value"
              @run-case="onRunSingleCase($event)"
              @run-personal="studio.runOnPersonalInput()"
              @add-custom-test="studio.addCustomTest($event)"
              @remove-custom-test="studio.removeCustomTest($event)"
              @reset-extracted-test="studio.resetExtractedTest($event)"
              @promote-extracted-test="studio.promoteExtractedTestToCustom($event)"
              @update-test="(id, patch) => studio.updateTestCase(id, patch)"
              @fill-answer="(part, val) => studio.fillAnswerOnPage(part, val)"
              @submit-answer="(part, val) => studio.submitAnswerOnPage(part, val)"
              @jump-to-line="onJumpToLine"
            />
          </template>
        </SplitPane>
      </div>

      <!-- NARROW / DOCKED-RIGHT LAYOUT (< 960px container width) -->
      <div v-else class="layout-narrow" data-testid="layout-narrow">
        <nav
          v-show="!editorExpanded"
          class="narrow-tabs"
          role="tablist"
          aria-label="Разделы студии"
        >
          <button
            type="button"
            role="tab"
            class="narrow-tab"
            :class="{ active: narrowTab === 'brief' }"
            :aria-selected="narrowTab === 'brief'"
            :tabindex="narrowTab === 'brief' ? 0 : -1"
            data-testid="narrow-tab-brief"
            @click="narrowTab = 'brief'"
            @keydown="onNarrowTabKeyDown"
          >
            1. Суть и Алгоритмы
          </button>
          <button
            type="button"
            role="tab"
            class="narrow-tab"
            :class="{ active: narrowTab === 'code' }"
            :aria-selected="narrowTab === 'code'"
            :tabindex="narrowTab === 'code' ? 0 : -1"
            data-testid="narrow-tab-code"
            @click="narrowTab = 'code'"
            @keydown="onNarrowTabKeyDown"
          >
            2. Код aoc-lang
          </button>
          <button
            type="button"
            role="tab"
            class="narrow-tab"
            :class="{ active: narrowTab === 'tests' }"
            :aria-selected="narrowTab === 'tests'"
            :tabindex="narrowTab === 'tests' ? 0 : -1"
            data-testid="narrow-tab-tests"
            @click="narrowTab = 'tests'"
            @keydown="onNarrowTabKeyDown"
          >
            3. Тесты ({{ studio.testSummary.value.passed }}/{{ studio.testSummary.value.total }})
          </button>
        </nav>

        <div class="narrow-body">
          <LeftSidebar
            v-if="!editorExpanded && narrowTab === 'brief'"
            :snapshot="studio.snapshot.value"
            :brief="studio.brief.value"
            :view-mode="studio.briefViewMode.value"
            :translation-progress="studio.translationProgress.value"
            :translated-blocks="studio.translatedBlocks.value"
            :translating="studio.translating.value"
            :input-shape="studio.inputShape.value"
            :recommendations="studio.recommendations.value"
            :expects-ascii-art="Boolean(studio.brief.value?.expectsAsciiArt)"
            :sections-open="studio.leftSectionsOpen.value"
            :split-pct="studio.leftSidebarSplitPct.value"
            @set-view-mode="studio.setBriefViewMode"
            @activate-translator="studio.activateBuiltInTranslator"
            @hover-block="studio.highlightBlock"
            @brief-copied="studio.notifyBriefCopied"
            @insert-template="onInsertTemplate"
            @toggle-section="studio.toggleLeftSection"
            @update-split-pct="(pct, persist) => studio.setLeftSidebarSplitPct(pct, persist)"
          />

          <PlaygroundPane
            v-else-if="editorExpanded || narrowTab === 'code'"
            ref="narrowPlayground"
            :code="studio.code.value"
            :profile="studio.profile.value"
            :project-files="studio.projectFiles.value"
            :day-key="studio.dayKey.value"
            :active-file="studio.activeFile.value"
            :generated-rust="studio.generatedRust.value"
            :block-name="studio.blockName.value"
            :theme="resolvedTheme"
            :diagnostics="studio.diagnostics.value"
            :warnings="studio.warnings.value"
            :symbols="studio.liveSymbols.value"
            :lint-ok="studio.lintOk.value"
            :is-running="studio.isRunning.value"
            :wasm-ready="studio.wasmReady.value"
            :expanded="editorExpanded"
            :inspected-test-case="studio.inspectedTestCase.value"
            :inspected-result="studio.inspectedCaseResult.value"
            :active-running-case-id="studio.activeRunningCaseId.value"
            :output-collapsed="studio.exampleOutputCollapsed.value"
            :output-split-pct="studio.exampleOutputSplitPct.value"
            @update:code="studio.code.value = $event"
            @update:profile="studio.setProfile($event)"
            @update:active-file="studio.setActiveFile($event)"
            @add-project-file="studio.addProjectFile($event)"
            @update-project-file="(name, content) => studio.updateProjectFile(name, content)"
            @remove-project-file="studio.removeProjectFile($event)"
            @run-examples="studio.runExampleSuite()"
            @run-personal="studio.runOnPersonalInput()"
            @kill-run="studio.killExecution()"
            @open-generated-rust="studio.refreshGeneratedRust()"
            @toggle-expand="onToggleEditorExpand"
            @toggle-output-collapse="studio.toggleExampleOutputCollapse()"
            @close-output="studio.closeExampleOutput()"
            @rerun-inspected="studio.rerunInspectedCase()"
            @update-output-split-pct="(pct, persist) => studio.setExampleOutputSplitPct(pct, persist)"
          />

          <TestBenchPane
            v-else
            :snapshot="studio.snapshot.value"
            :test-cases="studio.allTestCases.value"
            :run-results="studio.runResults.value"
            :personal-result="studio.personalResult.value"
            :personal-input-loading="studio.personalInputLoading.value"
            :personal-input-error="studio.personalInputError.value"
            :active-running-case-id="studio.activeRunningCaseId.value"
            :inspected-case-id="studio.inspectedCaseId.value"
            :test-summary="studio.testSummary.value"
            :submitted-answers="studio.submittedAnswers.value"
            :submitting-part="studio.submittingPart.value"
            :last-submit-notice="studio.lastSubmitNotice.value"
            :modified-extracted-ids="studio.modifiedExtractedIds.value"
            @run-case="onRunSingleCase($event)"
            @run-personal="studio.runOnPersonalInput()"
            @add-custom-test="studio.addCustomTest($event)"
            @remove-custom-test="studio.removeCustomTest($event)"
            @reset-extracted-test="studio.resetExtractedTest($event)"
            @promote-extracted-test="studio.promoteExtractedTestToCustom($event)"
            @update-test="(id, patch) => studio.updateTestCase(id, patch)"
            @fill-answer="(part, val) => studio.fillAnswerOnPage(part, val)"
            @submit-answer="(part, val) => studio.submitAnswerOnPage(part, val)"
            @jump-to-line="onJumpToLine"
          />
        </div>

        <footer v-show="!editorExpanded" class="sticky-run-bar" data-testid="sticky-run-bar">
          <button
            v-if="!studio.isRunning.value"
            type="button"
            class="bar-btn bar-primary"
            :disabled="!studio.wasmReady.value"
            @click="studio.runExampleSuite()"
          >
            ▶ Тесты ({{ studio.testSummary.value.passed }}/{{ studio.testSummary.value.total }})
          </button>
          <button
            v-if="!studio.isRunning.value"
            type="button"
            class="bar-btn bar-gold"
            :disabled="!studio.wasmReady.value"
            @click="studio.runOnPersonalInput()"
          >
            ⚡ Мой ввод
          </button>
          <button
            v-else
            type="button"
            class="bar-btn bar-danger"
            @click="studio.killExecution()"
          >
            ⏹ Стоп
          </button>
        </footer>
      </div>
    </main>

    <div v-if="studio.toastMessage.value" class="toast" role="status" data-testid="studio-toast">
      {{ studio.toastMessage.value }}
    </div>
  </div>
</template>

<style scoped>
.studio-shell {
  display: flex;
  flex-direction: column;
  height: 100%;
  width: 100%;
  background: var(--bg-canvas);
  color: var(--text-primary);
  position: relative;
}

.error-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 0.45rem 0.85rem;
  background: var(--accent-danger-soft);
  border-bottom: 1px solid var(--accent-danger);
  color: var(--accent-danger);
  font-size: var(--fs-ui);
}

.save-error-actions {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  flex-shrink: 0;
}

.retry-save-btn {
  padding: 0.22rem 0.65rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--btn-danger-bg);
  background: var(--btn-danger-bg);
  color: var(--btn-on-accent);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 700;
  cursor: pointer;
  white-space: nowrap;
}

.retry-save-btn:hover {
  background: var(--btn-danger-hover);
  border-color: var(--btn-danger-hover);
}

.discard-save-btn {
  padding: 0.22rem 0.65rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  cursor: pointer;
  white-space: nowrap;
}

.discard-save-btn:hover {
  border-color: var(--accent-danger);
  color: var(--accent-danger);
}

.workspace-container {
  flex: 1;
  min-height: 0;
  display: flex;
  container-type: inline-size;
  container-name: workspace;
  overflow: hidden;
}

.layout-wide {
  display: flex;
  flex: 1;
  min-height: 0;
  width: 100%;
}

.layout-narrow {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  width: 100%;
}

.narrow-tabs {
  display: flex;
  gap: 0.25rem;
  padding: 0.4rem 0.65rem;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-subtle);
}

.narrow-tab {
  flex: 1;
  padding: 0.35rem 0.5rem;
  border-radius: var(--radius-sm);
  border: 1px solid transparent;
  background: transparent;
  color: var(--text-muted);
  font-size: var(--fs-meta);
  font-weight: 700;
  cursor: pointer;
}

.narrow-tab.active {
  background: var(--bg-elevated);
  border-color: var(--accent-emerald);
  color: var(--text-primary);
}

.narrow-body {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.sticky-run-bar {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.5rem 0.7rem;
  background: var(--bg-surface);
  border-top: 1px solid var(--border-strong);
  flex-shrink: 0;
}

.bar-btn {
  flex: 1;
  padding: 0.4rem 0.7rem;
  border-radius: var(--radius-sm);
  border: 1px solid transparent;
  font-size: var(--fs-ui);
  font-weight: 700;
  cursor: pointer;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.bar-btn:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}

.bar-primary {
  background: var(--btn-emerald-bg);
  border-color: var(--btn-emerald-bg);
  color: var(--btn-on-accent);
}

.bar-primary:hover:not(:disabled) {
  background: var(--btn-emerald-hover);
  border-color: var(--btn-emerald-hover);
  color: var(--btn-on-accent);
}

.bar-gold {
  background: var(--accent-gold-soft);
  border-color: var(--accent-gold);
  color: var(--accent-gold);
}

.bar-gold:hover:not(:disabled) {
  background: var(--btn-gold-solid);
  border-color: var(--btn-gold-solid);
  color: var(--btn-on-accent);
}

.bar-danger {
  background: var(--btn-danger-bg);
  border-color: var(--btn-danger-bg);
  color: var(--btn-on-accent);
}

.bar-danger:hover {
  background: var(--btn-danger-hover);
  border-color: var(--btn-danger-hover);
  color: var(--btn-on-accent);
}

.toast {
  position: fixed;
  right: 1rem;
  bottom: 1rem;
  z-index: 999;
  padding: 0.55rem 0.9rem;
  border-radius: var(--radius-md);
  background: var(--bg-elevated);
  border: 1px solid var(--accent-emerald);
  color: var(--text-primary);
  font-size: var(--fs-ui);
  box-shadow: var(--shadow-md);
}
</style>
