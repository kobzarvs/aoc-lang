<script setup lang="ts">
import { onBeforeUnmount, ref, useTemplateRef, watch } from 'vue';

const DEFAULT_RATIOS: [number, number, number] = [32, 40, 28];
const MIN_PCT = 18;
const MAX_PCT = 64;

const props = withDefaults(
  defineProps<{
    initialRatios?: [number, number, number];
    centerExpanded?: boolean;
  }>(),
  {
    initialRatios: () => [32, 40, 28],
    centerExpanded: false,
  },
);

const emit = defineEmits<{
  updateRatios: [ratios: [number, number, number], persist: boolean];
}>();

const ratios = ref<[number, number, number]>([...props.initialRatios]);
const containerRef = useTemplateRef<HTMLDivElement>('container');
const draggingHandle = ref<0 | 1 | null>(null);

let dragStartX = 0;
let dragStartRatios: [number, number, number] = [...props.initialRatios];
let didDragMove = false;
let activePointerId: number | null = null;
let activeResizerEl: HTMLElement | null = null;

watch(
  () => props.initialRatios,
  (next) => {
    if (draggingHandle.value !== null) return;
    if (
      next[0] !== ratios.value[0] ||
      next[1] !== ratios.value[1] ||
      next[2] !== ratios.value[2]
    ) {
      ratios.value = [...next];
    }
  },
  { deep: true },
);

function computeClampedPair(
  base: [number, number, number],
  idx: 0 | 1,
  deltaPct: number,
): [number, number, number] {
  const next: [number, number, number] = [...base];
  const pairTotal = base[idx]! + base[idx + 1]!;
  const maxForA = Math.min(MAX_PCT, pairTotal - MIN_PCT);
  const clampedA = Math.max(MIN_PCT, Math.min(maxForA, base[idx]! + deltaPct));
  const clampedB = pairTotal - clampedA;
  next[idx] = Number(clampedA.toFixed(2));
  next[idx + 1] = Number(clampedB.toFixed(2));
  return next;
}

function onWindowPointerMove(event: PointerEvent): void {
  if (draggingHandle.value === null || !containerRef.value) return;
  const width = containerRef.value.getBoundingClientRect().width;
  if (width <= 0) return;
  const deltaPct = ((event.clientX - dragStartX) / width) * 100;
  ratios.value = computeClampedPair(dragStartRatios, draggingHandle.value, deltaPct);
  didDragMove = true;
  emit('updateRatios', [...ratios.value], false);
}

function cleanupDragListeners(): void {
  window.removeEventListener('pointermove', onWindowPointerMove);
  window.removeEventListener('pointerup', stopDrag);
  window.removeEventListener('pointercancel', stopDrag);
  if (activeResizerEl && activePointerId !== null) {
    try {
      if (activeResizerEl.hasPointerCapture?.(activePointerId)) {
        activeResizerEl.releasePointerCapture?.(activePointerId);
      }
    } catch {
      // Ignore synthetic pointer capture release errors
    }
  }
  activeResizerEl = null;
  activePointerId = null;
}

function stopDrag(): void {
  if (draggingHandle.value === null) return;
  draggingHandle.value = null;
  cleanupDragListeners();
  if (didDragMove) {
    emit('updateRatios', [...ratios.value], true);
  }
}

function startDrag(handleIdx: 0 | 1, event: PointerEvent): void {
  if (event.pointerType === 'mouse' && event.button !== 0) return;
  event.preventDefault();
  const target = event.currentTarget as HTMLElement | null;
  activeResizerEl = target;
  activePointerId = event.pointerId;
  try {
    target?.setPointerCapture?.(event.pointerId);
  } catch {
    // Ignore synthetic PointerEvents without active capture
  }
  draggingHandle.value = handleIdx;
  dragStartX = event.clientX;
  dragStartRatios = [...ratios.value];
  didDragMove = false;
  window.addEventListener('pointermove', onWindowPointerMove);
  window.addEventListener('pointerup', stopDrag);
  window.addEventListener('pointercancel', stopDrag);
}

function onKeyDown(handleIdx: 0 | 1, event: KeyboardEvent): void {
  if (event.key === 'ArrowLeft') {
    event.preventDefault();
    ratios.value = computeClampedPair(ratios.value, handleIdx, -2);
    emit('updateRatios', [...ratios.value], true);
  } else if (event.key === 'ArrowRight') {
    event.preventDefault();
    ratios.value = computeClampedPair(ratios.value, handleIdx, 2);
    emit('updateRatios', [...ratios.value], true);
  } else if (event.key === 'Home') {
    event.preventDefault();
    ratios.value = computeClampedPair(ratios.value, handleIdx, -100);
    emit('updateRatios', [...ratios.value], true);
  } else if (event.key === 'End') {
    event.preventDefault();
    ratios.value = computeClampedPair(ratios.value, handleIdx, 100);
    emit('updateRatios', [...ratios.value], true);
  }
}

function resetRatios(): void {
  ratios.value = [...DEFAULT_RATIOS];
  emit('updateRatios', [...ratios.value], true);
}

onBeforeUnmount(() => {
  draggingHandle.value = null;
  cleanupDragListeners();
});
</script>

<template>
  <div
    ref="container"
    class="split-grid"
    :class="{ 'center-expanded': centerExpanded, 'is-dragging': draggingHandle !== null }"
    data-testid="split-pane"
  >
    <section
      v-show="!centerExpanded"
      class="pane"
      :style="{ flexBasis: `${ratios[0]}%` }"
      data-testid="split-pane-left"
    >
      <slot name="left" />
    </section>

    <div
      v-show="!centerExpanded"
      class="resizer"
      :class="{ 'is-dragging': draggingHandle === 0 }"
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      aria-label="Изменить ширину панели условия и редактора"
      :aria-valuenow="Math.round(ratios[0])"
      :aria-valuemin="MIN_PCT"
      :aria-valuemax="MAX_PCT"
      data-testid="split-resizer-0"
      @pointerdown="startDrag(0, $event)"
      @dblclick="resetRatios"
      @keydown="onKeyDown(0, $event)"
    />

    <section
      class="pane pane-center"
      :class="{ 'is-expanded': centerExpanded }"
      :style="centerExpanded ? { flexBasis: '100%' } : { flexBasis: `${ratios[1]}%` }"
      data-testid="split-pane-center"
    >
      <slot name="center" />
    </section>

    <div
      v-show="!centerExpanded"
      class="resizer"
      :class="{ 'is-dragging': draggingHandle === 1 }"
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      aria-label="Изменить ширину панели редактора и тестов"
      :aria-valuenow="Math.round(ratios[0] + ratios[1])"
      :aria-valuemin="MIN_PCT * 2"
      :aria-valuemax="100 - MIN_PCT"
      data-testid="split-resizer-1"
      @pointerdown="startDrag(1, $event)"
      @dblclick="resetRatios"
      @keydown="onKeyDown(1, $event)"
    />

    <section
      v-show="!centerExpanded"
      class="pane"
      :style="{ flexBasis: `${ratios[2]}%` }"
      data-testid="split-pane-right"
    >
      <slot name="right" />
    </section>
  </div>
</template>

<style scoped>
.split-grid {
  display: flex;
  flex: 1;
  min-height: 0;
  width: 100%;
  overflow: hidden;
}

.split-grid.is-dragging {
  user-select: none;
  cursor: col-resize;
}

.pane {
  display: flex;
  flex-direction: column;
  min-width: 220px;
  min-height: 0;
  overflow: hidden;
  flex-grow: 1;
  flex-shrink: 1;
}

.pane.is-expanded {
  min-width: 0;
  width: 100%;
  flex: 1 1 100%;
}

.resizer {
  width: 6px;
  flex: 0 0 6px;
  cursor: col-resize;
  touch-action: none;
  background: var(--border-subtle);
  position: relative;
  z-index: 4;
  transition: background-color 120ms ease;
}

.resizer::before {
  content: '';
  position: absolute;
  top: 0;
  bottom: 0;
  left: -4px;
  right: -4px;
}

.resizer:hover,
.resizer:focus-visible,
.resizer.is-dragging {
  background: var(--accent-emerald);
}
</style>
