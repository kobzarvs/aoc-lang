<script setup lang="ts">
import { computed, ref, useTemplateRef, watch } from 'vue';
import { HARNESS_CLIENT_KEY, usePort } from '@/di/keys';
import { useStudioState } from '@/composables/useStudioState';
import { useTheme } from '@/composables/useTheme';
import LeftSidebar from './LeftSidebar.vue';
import PlaygroundPane from './PlaygroundPane.vue';
import SplitPane from './SplitPane.vue';
import TestBenchPane from './TestBenchPane.vue';
import TopBar from './TopBar.vue';

const { resolvedTheme, toggleTheme } = useTheme();
const studio = useStudioState();
const harnessClient = usePort(HARNESS_CLIENT_KEY);

const scenarios = computed(() => harnessClient?.getScenarios() ?? []);
const activeScenarioId = ref<string | null>(harnessClient?.getScenarioId() ?? null);
const narrowTab = ref<'brief' | 'code' | 'tests'>('brief');
const editorExpanded = ref(false);
const widePlaygroundRef = useTemplateRef<InstanceType<typeof PlaygroundPane>>('widePlayground');
const narrowPlaygroundRef = useTemplateRef<InstanceType<typeof PlaygroundPane>>('narrowPlayground');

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

function onJumpToLine(line: number): void {
  narrowTab.value = 'code';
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

    <div v-if="studio.wasmBootError.value || studio.pageError.value" class="error-banner" role="alert">
      {{ studio.wasmBootError.value ?? studio.pageError.value }}
    </div>

    <main class="workspace-container">
      <!-- WIDE / DOCKED-BOTTOM LAYOUT (>= 960px container width) -->
      <div class="layout-wide" data-testid="layout-wide">
        <SplitPane :initial-ratios="[32, 40, 28]" :center-expanded="editorExpanded">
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
              @set-view-mode="studio.setBriefViewMode"
              @activate-translator="studio.activateBuiltInTranslator"
              @hover-block="studio.highlightBlock"
              @insert-template="onInsertTemplate"
              @toggle-section="studio.toggleLeftSection"
            />
          </template>

          <template #center>
            <PlaygroundPane
              ref="widePlayground"
              :code="studio.code.value"
              :generated-rust="studio.generatedRust.value"
              :block-name="studio.blockName.value"
              :theme="resolvedTheme"
              :diagnostics="studio.diagnostics.value"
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
              @run-case="onRunSingleCase($event)"
              @run-personal="studio.runOnPersonalInput()"
              @add-custom-test="studio.addCustomTest($event)"
              @remove-custom-test="studio.removeCustomTest($event)"
              @update-test="(id, patch) => studio.updateTestCase(id, patch)"
              @fill-answer="(part, val) => studio.fillAnswerOnPage(part, val)"
              @submit-answer="(part, val) => studio.submitAnswerOnPage(part, val)"
              @jump-to-line="onJumpToLine"
            />
          </template>
        </SplitPane>
      </div>

      <!-- NARROW / DOCKED-RIGHT LAYOUT (< 960px container width) -->
      <div class="layout-narrow" data-testid="layout-narrow">
        <nav
          v-show="!editorExpanded"
          class="narrow-tabs"
          role="tablist"
          aria-label="Разделы студии"
        >
          <button
            type="button"
            class="narrow-tab"
            :class="{ active: narrowTab === 'brief' }"
            data-testid="narrow-tab-brief"
            @click="narrowTab = 'brief'"
          >
            1. Суть и Алгоритмы
          </button>
          <button
            type="button"
            class="narrow-tab"
            :class="{ active: narrowTab === 'code' }"
            data-testid="narrow-tab-code"
            @click="narrowTab = 'code'"
          >
            2. Код aoc-lang
          </button>
          <button
            type="button"
            class="narrow-tab"
            :class="{ active: narrowTab === 'tests' }"
            data-testid="narrow-tab-tests"
            @click="narrowTab = 'tests'"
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
            @set-view-mode="studio.setBriefViewMode"
            @activate-translator="studio.activateBuiltInTranslator"
            @hover-block="studio.highlightBlock"
            @insert-template="onInsertTemplate"
            @toggle-section="studio.toggleLeftSection"
          />

          <PlaygroundPane
            v-else-if="editorExpanded || narrowTab === 'code'"
            ref="narrowPlayground"
            :code="studio.code.value"
            :generated-rust="studio.generatedRust.value"
            :block-name="studio.blockName.value"
            :theme="resolvedTheme"
            :diagnostics="studio.diagnostics.value"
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
            @run-case="onRunSingleCase($event)"
            @run-personal="studio.runOnPersonalInput()"
            @add-custom-test="studio.addCustomTest($event)"
            @remove-custom-test="studio.removeCustomTest($event)"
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
  padding: 0.45rem 0.85rem;
  background: var(--accent-danger-soft);
  border-bottom: 1px solid var(--accent-danger);
  color: var(--accent-danger);
  font-size: var(--fs-ui);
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
  display: none;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  width: 100%;
}

@container workspace (max-width: 959px) {
  .layout-wide {
    display: none;
  }

  .layout-narrow {
    display: flex;
  }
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
