<script setup lang="ts">
import { ref, useTemplateRef } from 'vue';
import type {
  AlgoRecommendation,
  InputShape,
  PurifiedBrief,
  RawPuzzleSnapshot,
  TranslatedBlock,
  TranslationProgress,
} from '@/core/domain/schemas';
import type { BriefViewMode } from '@/composables/useStudioState';
import AlgoAdvisorPanel from './AlgoAdvisorPanel.vue';
import BriefPane from './BriefPane.vue';

const props = defineProps<{
  snapshot: RawPuzzleSnapshot | null;
  brief: PurifiedBrief | null;
  viewMode: BriefViewMode;
  translationProgress: TranslationProgress;
  translatedBlocks: Record<string, TranslatedBlock>;
  translating: boolean;
  inputShape: InputShape | null;
  recommendations: AlgoRecommendation[];
  expectsAsciiArt: boolean;
  sectionsOpen: { brief: boolean; advisor: boolean };
}>();

const emit = defineEmits<{
  setViewMode: [mode: BriefViewMode];
  activateTranslator: [];
  hoverBlock: [blockId: string | null];
  insertTemplate: [templateId: string];
  toggleSection: [section: 'brief' | 'advisor'];
}>();

const DEFAULT_SPLIT_PCT = 56;
const splitPct = ref(DEFAULT_SPLIT_PCT);
const stackRef = useTemplateRef<HTMLDivElement>('stack');
let dragging = false;

function clampSplit(next: number): void {
  splitPct.value = Math.max(20, Math.min(80, Number(next.toFixed(2))));
}

function startDrag(event: PointerEvent): void {
  const target = event.currentTarget as HTMLElement | null;
  target?.setPointerCapture(event.pointerId);
  dragging = true;
}

function onPointerMove(event: PointerEvent): void {
  if (!dragging || !stackRef.value) return;
  const height = stackRef.value.getBoundingClientRect().height;
  if (height <= 0) return;
  const deltaPct = (event.movementY / height) * 100;
  clampSplit(splitPct.value + deltaPct);
}

function stopDrag(): void {
  dragging = false;
}

function onResizerKeyDown(event: KeyboardEvent): void {
  if (event.key === 'ArrowUp') {
    event.preventDefault();
    clampSplit(splitPct.value - 4);
  } else if (event.key === 'ArrowDown') {
    event.preventDefault();
    clampSplit(splitPct.value + 4);
  } else if (event.key === 'Home') {
    event.preventDefault();
    splitPct.value = DEFAULT_SPLIT_PCT;
  }
}

function resetSplit(): void {
  splitPct.value = DEFAULT_SPLIT_PCT;
}
</script>

<template>
  <div
    ref="stack"
    class="left-sidebar"
    data-testid="left-sidebar"
    @pointermove="onPointerMove"
    @pointerup="stopDrag"
    @pointercancel="stopDrag"
  >
    <div
      class="sidebar-slot"
      :class="
        sectionsOpen.brief
          ? sectionsOpen.advisor
            ? 'slot-split'
            : 'slot-fill'
          : 'slot-collapsed'
      "
      :style="sectionsOpen.brief && sectionsOpen.advisor ? { flexBasis: `${splitPct}%` } : undefined"
    >
      <BriefPane
        :snapshot="snapshot"
        :brief="brief"
        :view-mode="viewMode"
        :translation-progress="translationProgress"
        :translated-blocks="translatedBlocks"
        :translating="translating"
        :collapsed="!sectionsOpen.brief"
        @set-view-mode="emit('setViewMode', $event)"
        @activate-translator="emit('activateTranslator')"
        @hover-block="emit('hoverBlock', $event)"
        @toggle-collapse="emit('toggleSection', 'brief')"
      />
    </div>

    <div
      v-if="sectionsOpen.brief && sectionsOpen.advisor"
      class="sidebar-sash"
      role="separator"
      tabindex="0"
      aria-orientation="horizontal"
      aria-label="Изменить высоту секций условия и алгоритмов"
      data-testid="left-sidebar-resizer"
      @pointerdown="startDrag"
      @dblclick="resetSplit"
      @keydown="onResizerKeyDown"
    />

    <div
      class="sidebar-slot"
      :class="
        sectionsOpen.advisor
          ? sectionsOpen.brief
            ? 'slot-split'
            : 'slot-fill'
          : 'slot-collapsed'
      "
      :style="
        sectionsOpen.brief && sectionsOpen.advisor
          ? { flexBasis: `${100 - splitPct}%` }
          : undefined
      "
    >
      <AlgoAdvisorPanel
        :input-shape="inputShape"
        :recommendations="recommendations"
        :expects-ascii-art="expectsAsciiArt"
        :collapsed="!sectionsOpen.advisor"
        @insert-template="emit('insertTemplate', $event)"
        @toggle-collapse="emit('toggleSection', 'advisor')"
      />
    </div>
  </div>
</template>

<style scoped>
.left-sidebar {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
  background: var(--bg-surface);
}

.sidebar-slot {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}

.slot-fill {
  flex: 1 1 0;
  min-height: 0;
}

.slot-split {
  flex-grow: 1;
  flex-shrink: 1;
  min-height: 84px;
}

.slot-collapsed {
  flex: 0 0 auto;
}

.slot-fill + .slot-collapsed {
  border-top: 1px solid var(--border-subtle);
}

.sidebar-sash {
  height: 5px;
  flex: 0 0 5px;
  cursor: row-resize;
  background: var(--border-subtle);
  transition: background-color 120ms ease;
}

.sidebar-sash:hover,
.sidebar-sash:focus-visible {
  background: var(--accent-emerald);
}
</style>
