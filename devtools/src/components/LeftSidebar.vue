<script setup lang="ts">
import { onBeforeUnmount, ref, useTemplateRef, watch } from 'vue';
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

const props = withDefaults(
  defineProps<{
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
    splitPct?: number;
  }>(),
  {
    splitPct: 56,
  },
);

const emit = defineEmits<{
  setViewMode: [mode: BriefViewMode];
  activateTranslator: [];
  hoverBlock: [blockId: string | null];
  briefCopied: [payload: { mode: BriefViewMode; ok: boolean }];
  insertTemplate: [templateId: string];
  toggleSection: [section: 'brief' | 'advisor'];
  updateSplitPct: [pct: number, persist: boolean];
}>();

const DEFAULT_SPLIT_PCT = 56;
const MIN_SPLIT_PCT = 20;
const MAX_SPLIT_PCT = 80;

const localSplitPct = ref(
  Math.max(MIN_SPLIT_PCT, Math.min(MAX_SPLIT_PCT, Number(props.splitPct.toFixed(2)))),
);
const stackRef = useTemplateRef<HTMLDivElement>('stack');
const dragging = ref(false);

let dragStartY = 0;
let dragStartPct = DEFAULT_SPLIT_PCT;
let didDragMove = false;
let activePointerId: number | null = null;
let activeSashEl: HTMLElement | null = null;

watch(
  () => props.splitPct,
  (next) => {
    if (dragging.value || typeof next !== 'number' || !Number.isFinite(next)) return;
    const clamped = Math.max(MIN_SPLIT_PCT, Math.min(MAX_SPLIT_PCT, Number(next.toFixed(2))));
    if (clamped !== localSplitPct.value) {
      localSplitPct.value = clamped;
    }
  },
);

function clampSplit(next: number, persist = false): void {
  const clamped = Math.max(MIN_SPLIT_PCT, Math.min(MAX_SPLIT_PCT, Number(next.toFixed(2))));
  localSplitPct.value = clamped;
  emit('updateSplitPct', clamped, persist);
}

function onWindowPointerMove(event: PointerEvent): void {
  if (!dragging.value || !stackRef.value) return;
  const height = stackRef.value.getBoundingClientRect().height;
  if (height <= 0) return;
  const deltaPct = ((event.clientY - dragStartY) / height) * 100;
  didDragMove = true;
  clampSplit(dragStartPct + deltaPct, false);
}

function cleanupDragListeners(): void {
  window.removeEventListener('pointermove', onWindowPointerMove);
  window.removeEventListener('pointerup', stopDrag);
  window.removeEventListener('pointercancel', stopDrag);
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

function stopDrag(): void {
  if (!dragging.value) return;
  dragging.value = false;
  cleanupDragListeners();
  if (didDragMove) {
    emit('updateSplitPct', localSplitPct.value, true);
  }
}

function startDrag(event: PointerEvent): void {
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
  dragging.value = true;
  dragStartY = event.clientY;
  dragStartPct = localSplitPct.value;
  didDragMove = false;
  window.addEventListener('pointermove', onWindowPointerMove);
  window.addEventListener('pointerup', stopDrag);
  window.addEventListener('pointercancel', stopDrag);
}

function onResizerKeyDown(event: KeyboardEvent): void {
  if (event.key === 'ArrowUp') {
    event.preventDefault();
    clampSplit(localSplitPct.value - 4, true);
  } else if (event.key === 'ArrowDown') {
    event.preventDefault();
    clampSplit(localSplitPct.value + 4, true);
  } else if (event.key === 'Home') {
    event.preventDefault();
    clampSplit(MIN_SPLIT_PCT, true);
  } else if (event.key === 'End') {
    event.preventDefault();
    clampSplit(MAX_SPLIT_PCT, true);
  }
}

function resetSplit(): void {
  clampSplit(DEFAULT_SPLIT_PCT, true);
}

onBeforeUnmount(() => {
  dragging.value = false;
  cleanupDragListeners();
});
</script>

<template>
  <div
    ref="stack"
    class="left-sidebar"
    :class="{ 'is-dragging': dragging }"
    data-testid="left-sidebar"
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
      :style="sectionsOpen.brief && sectionsOpen.advisor ? { flexBasis: `${localSplitPct}%` } : undefined"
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
        @brief-copied="emit('briefCopied', $event)"
        @toggle-collapse="emit('toggleSection', 'brief')"
      />
    </div>

    <div
      v-if="sectionsOpen.brief && sectionsOpen.advisor"
      class="sidebar-sash"
      :class="{ 'is-dragging': dragging }"
      role="separator"
      tabindex="0"
      aria-orientation="horizontal"
      aria-label="Изменить высоту секций условия и алгоритмов"
      :aria-valuenow="Math.round(localSplitPct)"
      :aria-valuemin="MIN_SPLIT_PCT"
      :aria-valuemax="MAX_SPLIT_PCT"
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
          ? { flexBasis: `${100 - localSplitPct}%` }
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

.left-sidebar.is-dragging {
  user-select: none;
  cursor: row-resize;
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
  touch-action: none;
  background: var(--border-subtle);
  position: relative;
  z-index: 4;
  transition: background-color 120ms ease;
}

.sidebar-sash::before {
  content: '';
  position: absolute;
  left: 0;
  right: 0;
  top: -5px;
  bottom: -4px;
}

.sidebar-sash:hover,
.sidebar-sash:focus-visible,
.sidebar-sash.is-dragging {
  background: var(--accent-emerald);
}
</style>
