<script setup lang="ts">
import {
  computed,
  onBeforeUnmount,
  onMounted,
  ref,
  useTemplateRef,
  watch,
} from 'vue';
import type { VisSceneIR, VisTrace } from '@/core/domain/schemas';
import VisCanvas2D from './VisCanvas2D.vue';
import VisChart1D from './VisChart1D.vue';
import VisFooterBar from './VisFooterBar.vue';
import type { VisThemeMode } from './palette';

const SPEED_OPTIONS = [0.5, 1, 4, 16] as const;
type PlaybackSpeed = (typeof SPEED_OPTIONS)[number];

const props = withDefaults(
  defineProps<{
    trace: VisTrace;
    theme: VisThemeMode;
    maximized?: boolean;
    targetLabel?: string;
  }>(),
  {
    maximized: false,
    targetLabel: '',
  },
);

const emit = defineEmits<{
  'update:maximized': [value: boolean];
}>();

const stageRootRef = useTemplateRef<HTMLElement>('stageRoot');
const canvas2dRef = useTemplateRef<InstanceType<typeof VisCanvas2D>>('canvas2d');

const activeSceneIdx = ref(0);
const stepBySceneId = ref<Record<number, number>>({});
const hiddenGroupsBySceneId = ref<Record<number, string[]>>({});
const isPlaying = ref(false);
const playbackSpeed = ref<PlaybackSpeed>(1);

let playTimer: ReturnType<typeof setTimeout> | undefined;

const scenes = computed<VisSceneIR[]>(() => props.trace.scenes ?? []);

const activeScene = computed<VisSceneIR | null>(() => {
  if (scenes.value.length === 0) return null;
  const idx = Math.max(0, Math.min(scenes.value.length - 1, activeSceneIdx.value));
  return scenes.value[idx] ?? null;
});

const totalSteps = computed(() => activeScene.value?.steps.length ?? 0);

const currentStep = computed<number>({
  get() {
    const sc = activeScene.value;
    if (!sc || sc.steps.length === 0) return 1;
    const stored = stepBySceneId.value[sc.id];
    if (stored === undefined) {
      return sc.steps.length;
    }
    return Math.max(1, Math.min(sc.steps.length, stored));
  },
  set(val: number) {
    const sc = activeScene.value;
    if (!sc || sc.steps.length === 0) return;
    const clamped = Math.max(1, Math.min(sc.steps.length, Math.round(val)));
    stepBySceneId.value = {
      ...stepBySceneId.value,
      [sc.id]: clamped,
    };
  },
});

const currentStepObj = computed(() => {
  const sc = activeScene.value;
  if (!sc || sc.steps.length === 0) return null;
  return sc.steps[currentStep.value - 1] ?? null;
});

const activeHiddenGroups = computed<ReadonlySet<string>>(() => {
  const sc = activeScene.value;
  if (!sc) return new Set();
  return new Set(hiddenGroupsBySceneId.value[sc.id] ?? []);
});

const isChartScene = computed(() => {
  const sc = activeScene.value;
  if (!sc) return false;
  if (sc.kind === 'chart') return true;
  if (sc.items.length === 0) return false;
  return sc.items.every((it) => it.op === 'chart' || it.op === 'intervals');
});

const footerCaption = computed(() => {
  const sc = activeScene.value;
  if (!sc) return '';
  const stepCap = currentStepObj.value?.caption?.trim();
  if (stepCap) return stepCap;
  if (sc.caption?.trim()) return sc.caption.trim();
  if (sc.scale === '1:1' && !isChartScene.value) {
    return `${sc.name} · масштаб 1:1`;
  }
  return '';
});

function stopPlayback(): void {
  isPlaying.value = false;
  if (playTimer !== undefined) {
    clearTimeout(playTimer);
    playTimer = undefined;
  }
}

function scheduleNextPlayStep(): void {
  if (!isPlaying.value) return;
  const sc = activeScene.value;
  if (!sc || sc.steps.length === 0) {
    stopPlayback();
    return;
  }
  if (currentStep.value >= sc.steps.length) {
    stopPlayback();
    return;
  }
  const baseMs = currentStepObj.value?.ms ?? 800;
  const delayMs = Math.max(16, Math.round(baseMs / playbackSpeed.value));
  playTimer = setTimeout(() => {
    if (!isPlaying.value) return;
    if (currentStep.value < totalSteps.value) {
      currentStep.value += 1;
      if (currentStep.value >= totalSteps.value) {
        stopPlayback();
      } else {
        scheduleNextPlayStep();
      }
    } else {
      stopPlayback();
    }
  }, delayMs);
}

function togglePlay(): void {
  if (totalSteps.value === 0) return;
  if (isPlaying.value) {
    stopPlayback();
    return;
  }
  if (currentStep.value >= totalSteps.value) {
    currentStep.value = 1;
  }
  isPlaying.value = true;
  scheduleNextPlayStep();
}

function stepBy(delta: number): void {
  if (totalSteps.value === 0) return;
  stopPlayback();
  currentStep.value = Math.max(1, Math.min(totalSteps.value, currentStep.value + delta));
}

function jumpToStep(target: number): void {
  if (totalSteps.value === 0) return;
  stopPlayback();
  currentStep.value = target;
}

function setSpeed(speed: PlaybackSpeed): void {
  playbackSpeed.value = speed;
  if (isPlaying.value) {
    if (playTimer !== undefined) clearTimeout(playTimer);
    scheduleNextPlayStep();
  }
}

function selectScene(idx: number): void {
  if (idx < 0 || idx >= scenes.value.length) return;
  stopPlayback();
  activeSceneIdx.value = idx;
}

function toggleGroup(groupName: string, solo: boolean): void {
  const sc = activeScene.value;
  if (!sc) return;
  const current = new Set(hiddenGroupsBySceneId.value[sc.id] ?? []);

  if (solo) {
    const allOthers = sc.groups.map((g) => g.name).filter((n) => n !== groupName);
    const alreadySolo =
      !current.has(groupName) && allOthers.every((n) => current.has(n));
    hiddenGroupsBySceneId.value = {
      ...hiddenGroupsBySceneId.value,
      [sc.id]: alreadySolo ? [] : allOthers,
    };
    return;
  }

  if (current.has(groupName)) {
    current.delete(groupName);
  } else {
    current.add(groupName);
  }
  hiddenGroupsBySceneId.value = {
    ...hiddenGroupsBySceneId.value,
    [sc.id]: Array.from(current),
  };
}

function resetGroups(): void {
  const sc = activeScene.value;
  if (!sc) return;
  hiddenGroupsBySceneId.value = {
    ...hiddenGroupsBySceneId.value,
    [sc.id]: [],
  };
}

function toggleMaximize(): void {
  emit('update:maximized', !props.maximized);
}

function onStageKeyDown(event: KeyboardEvent): void {
  const target = event.target as HTMLElement | null;
  if (
    target &&
    (target.tagName === 'TEXTAREA' ||
      target.tagName === 'SELECT' ||
      (target.tagName === 'INPUT' && (target as HTMLInputElement).type !== 'range') ||
      target.isContentEditable)
  ) {
    return;
  }

  switch (event.key) {
    case ' ':
      if (target?.closest('button, a, [role="button"], [role="tab"]')) {
        return;
      }
      if (totalSteps.value > 0) {
        event.preventDefault();
        togglePlay();
      }
      break;
    case 'ArrowLeft':
      if (totalSteps.value > 0) {
        event.preventDefault();
        stepBy(-1);
      }
      break;
    case 'ArrowRight':
      if (totalSteps.value > 0) {
        event.preventDefault();
        stepBy(1);
      }
      break;
    case 'Home':
      if (totalSteps.value > 0) {
        event.preventDefault();
        jumpToStep(1);
      }
      break;
    case 'End':
      if (totalSteps.value > 0) {
        event.preventDefault();
        jumpToStep(totalSteps.value);
      }
      break;
    case '+':
    case '=':
      event.preventDefault();
      canvas2dRef.value?.zoomIn();
      break;
    case '-':
    case '_':
      event.preventDefault();
      canvas2dRef.value?.zoomOut();
      break;
    case '0':
      event.preventDefault();
      canvas2dRef.value?.resetView();
      break;
    case 'Escape':
      if (props.maximized) {
        event.preventDefault();
        emit('update:maximized', false);
      }
      break;
    default:
      break;
  }
}

function onWindowKeyDown(event: KeyboardEvent): void {
  if (event.key === 'Escape' && props.maximized) {
    event.preventDefault();
    emit('update:maximized', false);
  }
}

watch(
  () => props.trace,
  (nextTrace) => {
    stopPlayback();
    if (activeSceneIdx.value >= nextTrace.scenes.length) {
      activeSceneIdx.value = 0;
    }
    stepBySceneId.value = {};
    hiddenGroupsBySceneId.value = {};
  },
);

onMounted(() => {
  window.addEventListener('keydown', onWindowKeyDown);
});

onBeforeUnmount(() => {
  stopPlayback();
  window.removeEventListener('keydown', onWindowKeyDown);
});
</script>

<template>
  <section
    ref="stageRoot"
    class="vis-stage-pane"
    tabindex="0"
    aria-label="Интерактивная сцена визуализации"
    data-testid="vis-stage-pane"
    @keydown="onStageKeyDown"
  >
    <!-- Top Title & Speed / Maximize Row -->
    <header class="vis-title-bar" data-testid="vis-title-bar">
      <div class="vis-title-group">
        <span class="vis-title-text" data-testid="vis-title-text">
          {{ trace.title || 'Визуализация' }}
        </span>
        <span v-if="targetLabel" class="vis-target-chip">
          {{ targetLabel }}
        </span>
        <span
          v-if="trace.truncated"
          class="vis-truncated-pill"
          data-testid="vis-truncated-notice"
          title="Достигнут мягкий лимит буфера визуализации; ответы Part 1 / Part 2 не затронуты"
        >
          ⚠ Трасса сокращена
        </span>
      </div>

      <div class="vis-title-actions">
        <div
          v-if="totalSteps > 0"
          class="vis-speed-pills"
          role="group"
          aria-label="Скорость анимации"
          data-testid="vis-speed-group"
        >
          <button
            v-for="spd in SPEED_OPTIONS"
            :key="spd"
            type="button"
            class="speed-pill-btn"
            :class="{ active: playbackSpeed === spd }"
            :aria-pressed="playbackSpeed === spd"
            :data-testid="`vis-speed-${spd}`"
            @click="setSpeed(spd)"
          >
            {{ spd }}×
          </button>
        </div>

        <button
          type="button"
          class="vis-maximize-btn"
          :class="{ active: maximized }"
          :aria-pressed="maximized"
          :title="
            maximized
              ? 'Восстановить разделение с редактором (Esc)'
              : 'Развернуть визуализацию на всю рабочую область'
          "
          data-testid="vis-maximize-btn"
          @click="toggleMaximize"
        >
          ⤢
        </button>
      </div>
    </header>

    <!-- Scene Tabs & Timeline Stepper Row -->
    <div
      v-if="scenes.length > 0"
      class="vis-controls-bar"
      data-testid="vis-controls-bar"
    >
      <div class="vis-scene-tabs" role="tablist" aria-label="Сцены визуализации">
        <button
          v-for="(sc, idx) in scenes"
          :key="`${sc.id}-${idx}`"
          type="button"
          role="tab"
          class="scene-tab-pill"
          :class="{ active: idx === activeSceneIdx }"
          :aria-selected="idx === activeSceneIdx"
          :data-testid="`vis-scene-tab-${idx}`"
          @click="selectScene(idx)"
        >
          {{ sc.name }}
        </button>
      </div>

      <div
        v-if="totalSteps > 0"
        class="vis-stepper-controls"
        data-testid="vis-stepper-controls"
      >
        <button
          type="button"
          class="vis-play-btn"
          :class="{ playing: isPlaying }"
          :aria-label="isPlaying ? 'Пауза (Space)' : 'Воспроизвести шаги (Space)'"
          :title="isPlaying ? 'Пауза (Space)' : 'Воспроизвести шаги (Space)'"
          data-testid="vis-play-btn"
          @click="togglePlay"
        >
          {{ isPlaying ? '⏸' : '▶' }}
        </button>

        <input
          type="range"
          class="vis-scrubber"
          min="1"
          :max="totalSteps"
          :value="currentStep"
          aria-label="Шкала шагов анимации"
          data-testid="vis-timeline-scrubber"
          @input="jumpToStep(Number(($event.target as HTMLInputElement).value))"
        />

        <div class="vis-step-nav">
          <button
            type="button"
            class="step-arrow-btn"
            :disabled="currentStep <= 1"
            aria-label="Предыдущий шаг (←)"
            title="Предыдущий шаг (←)"
            data-testid="vis-step-prev"
            @click="stepBy(-1)"
          >
            ‹
          </button>
          <span class="step-counter" data-testid="vis-step-indicator">
            Шаг {{ currentStep }}/{{ totalSteps }}
          </span>
          <button
            type="button"
            class="step-arrow-btn"
            :disabled="currentStep >= totalSteps"
            aria-label="Следующий шаг (→)"
            title="Следующий шаг (→)"
            data-testid="vis-step-next"
            @click="stepBy(1)"
          >
            ›
          </button>
        </div>
      </div>
    </div>

    <!-- Main 2D Canvas or 1D Chart Viewport -->
    <div class="vis-viewport-wrap">
      <template v-if="activeScene">
        <VisChart1D
          v-if="isChartScene"
          :scene="activeScene"
          :current-step="currentStep"
          :hidden-groups="activeHiddenGroups"
          :theme="theme"
        />
        <VisCanvas2D
          v-else
          ref="canvas2d"
          :scene="activeScene"
          :current-step="currentStep"
          :hidden-groups="activeHiddenGroups"
          :theme="theme"
        />
      </template>
      <div v-else class="vis-empty-state" data-testid="vis-empty-state">
        Сцены визуализации отсутствуют.
      </div>
    </div>

    <!-- Interactive Legend & Caption Footer -->
    <VisFooterBar
      v-if="activeScene"
      :groups="activeScene.groups"
      :hidden-groups="activeHiddenGroups"
      :caption="footerCaption"
      :theme="theme"
      @toggle-group="toggleGroup"
      @reset-groups="resetGroups"
    />
  </section>
</template>

<style scoped>
.vis-stage-pane {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  width: 100%;
  background: var(--bg-surface);
  color: var(--text-primary);
  outline: none;
}

.vis-stage-pane:focus-visible {
  outline: 2px solid #2563eb;
  outline-offset: -2px;
}

.vis-title-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.38rem 0.7rem;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-surface);
  flex-shrink: 0;
  flex-wrap: wrap;
}

.vis-title-group {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  min-width: 0;
  flex-wrap: wrap;
}

.vis-title-text {
  font-size: var(--fs-ui);
  font-weight: 700;
  color: var(--text-primary);
  letter-spacing: -0.01em;
}

.vis-target-chip {
  padding: 0.08rem 0.42rem;
  border-radius: 4px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-subtle);
  color: var(--text-secondary);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
}

.vis-truncated-pill {
  padding: 0.08rem 0.46rem;
  border-radius: 4px;
  background: var(--accent-amber-soft);
  color: var(--accent-amber);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 700;
}

.vis-title-actions {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
}

.vis-speed-pills {
  display: inline-flex;
  align-items: center;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  padding: 1px;
}

.speed-pill-btn {
  padding: 0.14rem 0.42rem;
  border-radius: 4px;
  border: none;
  background: transparent;
  color: var(--text-muted);
  font-family: var(--font-mono);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  cursor: pointer;
  line-height: 1.2;
}

.speed-pill-btn:hover {
  color: var(--text-primary);
}

.speed-pill-btn.active {
  background: #2563eb;
  color: #ffffff;
  font-weight: 700;
}

.speed-pill-btn.active:hover {
  background: #1d4ed8;
  color: #ffffff;
}

.vis-maximize-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 28px;
  min-height: 26px;
  padding: 0.14rem 0.45rem;
  border-radius: 6px;
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: max(0.75rem, var(--fs-ui));
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
}

.vis-maximize-btn:hover {
  background: var(--bg-hover);
}

.vis-maximize-btn.active {
  background: #2563eb;
  border-color: #2563eb;
  color: #ffffff;
}

.vis-maximize-btn.active:hover {
  background: #1d4ed8;
  border-color: #1d4ed8;
  color: #ffffff;
}

.vis-controls-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.6rem;
  padding: 0.38rem 0.7rem;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-surface);
  flex-shrink: 0;
  flex-wrap: wrap;
}

.vis-scene-tabs {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.35rem;
}

.scene-tab-pill {
  padding: 0.24rem 0.68rem;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  color: var(--text-secondary);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  line-height: 1.3;
  cursor: pointer;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.scene-tab-pill:hover {
  background: var(--bg-hover);
  border-color: var(--border-strong);
  color: var(--text-primary);
}

/* Active scene tab: #2563eb + #ffffff bold (>= 5.17:1 WCAG AA in dark & light) */
.scene-tab-pill.active {
  background: #2563eb;
  border-color: #2563eb;
  color: #ffffff;
  font-weight: 700;
}

.scene-tab-pill.active:hover {
  background: #1d4ed8;
  border-color: #1d4ed8;
  color: #ffffff;
}

.vis-stepper-controls {
  display: inline-flex;
  align-items: center;
  gap: 0.45rem;
  margin-left: auto;
  flex-wrap: wrap;
}

.vis-play-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 28px;
  min-height: 26px;
  padding: 0.16rem 0.48rem;
  border-radius: 6px;
  border: 1px solid #2563eb;
  background: #2563eb;
  color: #ffffff;
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
}

.vis-play-btn:hover {
  background: #1d4ed8;
  border-color: #1d4ed8;
  color: #ffffff;
}

.vis-scrubber {
  width: 96px;
  accent-color: #2563eb;
  cursor: pointer;
  font-size: max(0.75rem, var(--fs-meta));
}

.vis-step-nav {
  display: inline-flex;
  align-items: center;
  gap: 0.32rem;
}

.step-arrow-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 26px;
  min-height: 26px;
  padding: 0.12rem 0.4rem;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: max(0.75rem, var(--fs-ui));
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
}

.step-arrow-btn:hover:not(:disabled) {
  background: var(--bg-hover);
  border-color: var(--border-strong);
}

.step-arrow-btn:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.step-counter {
  font-family: var(--font-mono);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  color: var(--text-primary);
  white-space: nowrap;
  padding: 0 0.15rem;
}

.vis-viewport-wrap {
  flex: 1;
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.vis-empty-state {
  flex: 1;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-muted);
  font-size: var(--fs-ui);
}
</style>
