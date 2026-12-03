<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useId, watch } from 'vue';
import type { AvailableDay, PuzzleStarState } from '@/core/domain/schemas';

const props = defineProps<{
  year: number;
  currentDay: number | null;
  maxDays: 12 | 25;
  availableDays: AvailableDay[];
  loading: boolean;
  navigatingToDay: number | null;
}>();

const emit = defineEmits<{
  selectDay: [day: number];
}>();

const rootRef = ref<HTMLElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const listRef = ref<HTMLElement | null>(null);
const isOpen = ref(false);
const highlightedIndex = ref(0);
const menuStyle = ref<Record<string, string>>({});
const listboxId = `day-listbox-${useId()}`;

const isDisabled = computed(
  () => !props.loading && props.availableDays.length === 0,
);

const isNavigating = computed(() => props.navigatingToDay !== null);

const triggerDayText = computed(() => {
  if (props.navigatingToDay !== null) {
    return `День ${props.navigatingToDay}…`;
  }
  if (props.currentDay !== null) {
    return `День ${props.currentDay}`;
  }
  return 'Выбрать день';
});

function starsSymbol(stars: PuzzleStarState): string {
  if (stars === 2) return '★★';
  if (stars === 1) return '★';
  return '☆';
}

function starsAriaLabel(stars: PuzzleStarState): string {
  if (stars === 2) return '2 звезды';
  if (stars === 1) return '1 звезда';
  return '0 звёзд';
}

function starsClass(stars: PuzzleStarState): string {
  if (stars === 2) return 'stars-gold';
  if (stars === 1) return 'stars-amber';
  return 'stars-muted';
}

function updateMenuPosition(): void {
  const trigger = triggerRef.value;
  if (!trigger) {
    menuStyle.value = {};
    return;
  }
  const rect = trigger.getBoundingClientRect();
  if (rect.width <= 0 || rect.height <= 0) {
    menuStyle.value = {};
    return;
  }
  const width = Math.min(296, Math.max(232, window.innerWidth - 16));
  const left = Math.max(8, Math.min(rect.left, window.innerWidth - width - 8));
  const top = rect.bottom + 6;
  const maxHeight = Math.max(160, Math.min(340, window.innerHeight - top - 12));
  menuStyle.value = {
    position: 'fixed',
    top: `${Math.round(top)}px`,
    left: `${Math.round(left)}px`,
    width: `${Math.round(width)}px`,
    maxHeight: `${Math.round(maxHeight)}px`,
  };
}

function scrollHighlightedIntoView(): void {
  const listEl = listRef.value;
  if (!listEl) return;
  const options = listEl.querySelectorAll<HTMLElement>('[role="option"]');
  const target = options[highlightedIndex.value];
  if (target && typeof target.scrollIntoView === 'function') {
    target.scrollIntoView({ block: 'nearest' });
  }
}

function openMenu(): void {
  if (isDisabled.value) return;
  const currentIdx = props.availableDays.findIndex((item) => item.day === props.currentDay);
  highlightedIndex.value = currentIdx >= 0 ? currentIdx : 0;
  isOpen.value = true;
  updateMenuPosition();
  void nextTick(() => {
    updateMenuPosition();
    scrollHighlightedIntoView();
  });
}

function closeMenu(returnFocus = false): void {
  if (!isOpen.value) return;
  isOpen.value = false;
  if (returnFocus) {
    triggerRef.value?.focus();
  }
}

function toggleMenu(): void {
  if (isOpen.value) {
    closeMenu(false);
  } else {
    openMenu();
  }
}

function chooseDay(day: number): void {
  closeMenu(true);
  emit('selectDay', day);
}

function moveHighlight(delta: number): void {
  const total = props.availableDays.length;
  if (total === 0) return;
  highlightedIndex.value = (highlightedIndex.value + delta + total) % total;
  void nextTick(scrollHighlightedIntoView);
}

function onTriggerKeydown(event: KeyboardEvent): void {
  if (event.key === 'ArrowDown') {
    event.preventDefault();
    if (!isOpen.value) {
      openMenu();
    } else {
      moveHighlight(1);
    }
    return;
  }
  if (event.key === 'ArrowUp') {
    event.preventDefault();
    if (!isOpen.value) {
      openMenu();
    } else {
      moveHighlight(-1);
    }
    return;
  }
  if (event.key === 'Home' && isOpen.value) {
    event.preventDefault();
    highlightedIndex.value = 0;
    void nextTick(scrollHighlightedIntoView);
    return;
  }
  if (event.key === 'End' && isOpen.value) {
    event.preventDefault();
    highlightedIndex.value = Math.max(0, props.availableDays.length - 1);
    void nextTick(scrollHighlightedIntoView);
    return;
  }
  if (event.key === 'Enter' || event.key === ' ') {
    if (isOpen.value) {
      event.preventDefault();
      const chosen = props.availableDays[highlightedIndex.value];
      if (chosen) {
        chooseDay(chosen.day);
      } else {
        closeMenu(true);
      }
    }
    return;
  }
  if (event.key === 'Escape' && isOpen.value) {
    event.preventDefault();
    closeMenu(true);
    return;
  }
  if (event.key === 'Tab' && isOpen.value) {
    closeMenu(false);
  }
}

function onOutsidePointerDown(event: Event): void {
  if (!isOpen.value) return;
  const target = event.target as Node | null;
  if (target && rootRef.value?.contains(target)) return;
  closeMenu(false);
}

watch(isOpen, (open) => {
  if (open) {
    document.addEventListener('pointerdown', onOutsidePointerDown, true);
    window.addEventListener('resize', updateMenuPosition);
  } else {
    document.removeEventListener('pointerdown', onOutsidePointerDown, true);
    window.removeEventListener('resize', updateMenuPosition);
  }
});

watch(
  () => [props.year, props.currentDay] as const,
  () => {
    closeMenu(false);
  },
);

watch(
  () => props.availableDays.length,
  (len) => {
    if (len === 0) {
      highlightedIndex.value = 0;
    } else if (highlightedIndex.value >= len) {
      highlightedIndex.value = len - 1;
    }
  },
);

onBeforeUnmount(() => {
  document.removeEventListener('pointerdown', onOutsidePointerDown, true);
  window.removeEventListener('resize', updateMenuPosition);
});
</script>

<template>
  <div ref="rootRef" class="day-selector" data-testid="day-selector">
    <button
      ref="triggerRef"
      type="button"
      class="day-trigger"
      :class="{ 'is-open': isOpen, 'is-navigating': isNavigating }"
      data-testid="day-trigger"
      :disabled="isDisabled"
      aria-haspopup="listbox"
      :aria-expanded="isOpen"
      :aria-controls="listboxId"
      :aria-label="`Выбрать доступный день Advent of Code ${year}`"
      @click="toggleMenu"
      @keydown="onTriggerKeydown"
    >
      <span class="day-summary">{{ triggerDayText }}</span>
      <span class="era-tag">/{{ maxDays }}</span>
      <span v-if="isNavigating" class="nav-dot" aria-hidden="true" />
      <svg
        v-else-if="!isDisabled"
        class="chevron"
        :class="{ rotated: isOpen }"
        width="12"
        height="12"
        viewBox="0 0 12 12"
        fill="none"
        aria-hidden="true"
      >
        <path
          d="M2.5 4.25L6 7.75L9.5 4.25"
          stroke="currentColor"
          stroke-width="1.6"
          stroke-linecap="round"
          stroke-linejoin="round"
        />
      </svg>
    </button>

    <div
      v-if="isOpen"
      class="day-menu"
      :style="menuStyle"
      data-testid="day-dropdown-menu"
      @keydown="onTriggerKeydown"
    >
      <div class="menu-header">
        <span class="menu-title">Доступные дни · {{ year }}</span>
        <span class="menu-count" data-testid="day-available-count">
          {{ availableDays.length }}/{{ maxDays }}
        </span>
      </div>

      <div
        :id="listboxId"
        ref="listRef"
        class="menu-list"
        role="listbox"
        :aria-label="`Доступные дни ${year}`"
      >
        <div v-if="loading && availableDays.length === 0" class="menu-empty">
          Загрузка календаря…
        </div>
        <div v-else-if="availableDays.length === 0" class="menu-empty">
          Пока нет доступных дней
        </div>
        <button
          v-for="(item, idx) in availableDays"
          v-else
          :key="item.day"
          type="button"
          role="option"
          class="day-option"
          :class="{
            'is-selected': item.day === currentDay,
            'is-highlighted': idx === highlightedIndex,
          }"
          :aria-selected="item.day === currentDay"
          :data-testid="`day-option-${item.day}`"
          @mouseenter="highlightedIndex = idx"
          @click="chooseDay(item.day)"
        >
          <span class="option-main">
            <span class="option-num">{{ String(item.day).padStart(2, '0') }}</span>
            <span class="option-label">День {{ item.day }}</span>
            <span v-if="item.title" class="option-title" :title="item.title">
              {{ item.title }}
            </span>
          </span>

          <span class="option-meta">
            <span v-if="item.day === currentDay" class="option-check" aria-hidden="true">✓</span>
            <span
              class="option-stars"
              :class="starsClass(item.stars)"
              :aria-label="starsAriaLabel(item.stars)"
            >
              {{ starsSymbol(item.stars) }}
            </span>
          </span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.day-selector {
  position: relative;
  display: inline-flex;
  align-items: center;
}

.day-trigger {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.2rem 0.55rem 0.2rem 0.45rem;
  border-radius: 0 999px 999px 0;
  border: none;
  background: transparent;
  color: var(--text-primary);
  font-size: var(--fs-meta);
  font-weight: 600;
  line-height: 1.35;
  white-space: nowrap;
  cursor: pointer;
  transition: background-color 120ms ease, color 120ms ease;
}

.day-trigger:hover:not(:disabled),
.day-trigger.is-open {
  background: var(--bg-hover);
}

.day-trigger.is-navigating {
  color: var(--accent-gold);
}

.day-trigger:disabled {
  cursor: default;
  opacity: 0.85;
}

.day-summary {
  font-size: var(--fs-meta);
  color: var(--text-primary);
}

.era-tag {
  font-size: var(--fs-meta);
  color: var(--text-muted);
}

.chevron {
  margin-left: 0.1rem;
  color: var(--text-muted);
  flex-shrink: 0;
  transition: transform 150ms ease, color 120ms ease;
}

.day-trigger:hover:not(:disabled) .chevron,
.day-trigger.is-open .chevron {
  color: var(--accent-emerald);
}

.chevron.rotated {
  transform: rotate(180deg);
}

.nav-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
  margin-left: 0.15rem;
  background: var(--accent-gold);
  animation: pulse-dot 900ms ease-in-out infinite;
}

@keyframes pulse-dot {
  0%,
  100% {
    opacity: 0.35;
    transform: scale(0.85);
  }
  50% {
    opacity: 1;
    transform: scale(1.1);
  }
}

.day-menu {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  width: 280px;
  max-height: 320px;
  z-index: 1200;
  display: flex;
  flex-direction: column;
  background: var(--bg-surface);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-md);
  box-shadow: var(--shadow-md);
  overflow: hidden;
  animation: menu-enter 110ms ease-out;
}

@keyframes menu-enter {
  from {
    opacity: 0;
    transform: translateY(-4px);
  }
  to {
    opacity: 1;
    transform: translateY(0);
  }
}

.menu-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  padding: 0.5rem 0.7rem;
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
}

.menu-title {
  font-size: var(--fs-meta);
  font-weight: 700;
  color: var(--text-secondary);
}

.menu-count {
  font-size: var(--fs-meta);
  font-family: var(--font-mono);
  font-weight: 600;
  color: var(--text-muted);
  background: var(--bg-code);
  border: 1px solid var(--border-subtle);
  border-radius: 999px;
  padding: 0.05rem 0.45rem;
}

.menu-list {
  display: flex;
  flex-direction: column;
  gap: 0.2rem;
  padding: 0.35rem;
  overflow-y: auto;
  min-height: 0;
}

.menu-empty {
  padding: 0.75rem 0.6rem;
  font-size: var(--fs-meta);
  color: var(--text-muted);
  text-align: center;
}

.day-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  width: 100%;
  padding: 0.45rem 0.55rem;
  border-radius: var(--radius-sm);
  border: 1px solid transparent;
  background: transparent;
  color: var(--text-primary);
  font-size: var(--fs-ui);
  text-align: left;
  cursor: pointer;
  transition:
    background-color 100ms ease,
    border-color 100ms ease;
}

.day-option.is-highlighted {
  background: var(--bg-hover);
  border-color: var(--border-subtle);
}

.day-option.is-selected {
  background: var(--accent-emerald-soft);
  border-color: var(--accent-emerald);
}

.option-main {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  min-width: 0;
  flex: 1;
}

.option-num {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 1.75rem;
  padding: 0.08rem 0.25rem;
  border-radius: 4px;
  background: var(--bg-code);
  border: 1px solid var(--border-subtle);
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  color: var(--text-secondary);
  flex-shrink: 0;
}

.day-option.is-selected .option-num {
  background: var(--bg-surface);
  border-color: var(--accent-emerald);
  color: var(--accent-emerald);
}

.option-label {
  font-size: var(--fs-ui);
  font-weight: 600;
  color: var(--text-primary);
  white-space: nowrap;
  flex-shrink: 0;
}

.option-title {
  font-size: var(--fs-meta);
  color: var(--text-muted);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  min-width: 0;
}

.option-meta {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  flex-shrink: 0;
}

.option-check {
  font-size: var(--fs-meta);
  font-weight: 700;
  color: var(--accent-emerald);
}

.option-stars {
  font-size: var(--fs-meta);
  font-weight: 700;
  min-width: 1.5rem;
  text-align: right;
  line-height: 1.2;
}

.stars-gold {
  color: var(--accent-gold);
}

.stars-amber {
  color: var(--accent-amber);
}

.stars-muted {
  color: var(--text-muted);
}
</style>
