<script setup lang="ts">
import { ref, useTemplateRef } from 'vue';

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

const ratios = ref<[number, number, number]>([...props.initialRatios]);
const containerRef = useTemplateRef<HTMLDivElement>('container');
let activeHandle: 0 | 1 | null = null;

function clampPair(idx: 0 | 1, deltaPct: number): void {
  const minPct = 18;
  const next: [number, number, number] = [...ratios.value];
  const curA = next[idx];
  const curB = next[idx + 1]!;
  const a = curA + deltaPct;
  const b = curB - deltaPct;
  if (a >= minPct && b >= minPct) {
    next[idx] = Number(a.toFixed(2));
    next[idx + 1] = Number(b.toFixed(2));
    ratios.value = next;
  }
}

function startDrag(handleIdx: 0 | 1, event: PointerEvent): void {
  const target = event.currentTarget as HTMLElement | null;
  target?.setPointerCapture(event.pointerId);
  activeHandle = handleIdx;
}

function onPointerMove(event: PointerEvent): void {
  if (activeHandle === null || !containerRef.value) return;
  const width = containerRef.value.getBoundingClientRect().width;
  if (width <= 0) return;
  const deltaPct = (event.movementX / width) * 100;
  clampPair(activeHandle, deltaPct);
}

function stopDrag(): void {
  activeHandle = null;
}

function onKeyDown(handleIdx: 0 | 1, event: KeyboardEvent): void {
  if (event.key === 'ArrowLeft') {
    event.preventDefault();
    clampPair(handleIdx, -2);
  } else if (event.key === 'ArrowRight') {
    event.preventDefault();
    clampPair(handleIdx, 2);
  } else if (event.key === 'Home') {
    event.preventDefault();
    ratios.value = [...props.initialRatios];
  }
}

function resetRatios(): void {
  ratios.value = [...props.initialRatios];
}
</script>

<template>
  <div
    ref="container"
    class="split-grid"
    :class="{ 'center-expanded': centerExpanded }"
    data-testid="split-pane"
    @pointermove="onPointerMove"
    @pointerup="stopDrag"
    @pointercancel="stopDrag"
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
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      aria-label="Изменить ширину панели условия и редактора"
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
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      aria-label="Изменить ширину панели редактора и тестов"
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
  background: var(--border-subtle);
  position: relative;
  transition: background-color 120ms ease;
}

.resizer:hover,
.resizer:focus-visible {
  background: var(--accent-emerald);
}
</style>
