<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useId, watch } from 'vue';
import type { AvailableYear } from '@/core/domain/schemas';

const props = defineProps<{
  currentYear: number | null;
  availableYears: AvailableYear[];
  loading: boolean;
  navigatingToYear: number | null;
}>();

const emit = defineEmits<{
  selectYear: [year: number];
}>();

const rootRef = ref<HTMLElement | null>(null);
const triggerRef = ref<HTMLButtonElement | null>(null);
const listRef = ref<HTMLElement | null>(null);
const isOpen = ref(false);
const highlightedIndex = ref(0);
const menuStyle = ref<Record<string, string>>({});
const listboxId = `year-listbox-${useId()}`;

const isDisabled = computed(
  () => !props.loading && props.availableYears.length === 0,
);

const isNavigating = computed(() => props.navigatingToYear !== null);

const triggerYearText = computed(() => {
  if (props.navigatingToYear !== null) {
    return `${props.navigatingToYear}…`;
  }
  if (props.currentYear !== null) {
    return `${props.currentYear}`;
  }
  return 'Год';
});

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
  const width = Math.min(248, Math.max(204, window.innerWidth - 16));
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
  const currentIdx = props.availableYears.findIndex((item) => item.year === props.currentYear);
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

function chooseYear(year: number): void {
  closeMenu(true);
  emit('selectYear', year);
}

function moveHighlight(delta: number): void {
  const total = props.availableYears.length;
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
    highlightedIndex.value = Math.max(0, props.availableYears.length - 1);
    void nextTick(scrollHighlightedIntoView);
    return;
  }
  if (event.key === 'Enter' || event.key === ' ') {
    if (isOpen.value) {
      event.preventDefault();
      const chosen = props.availableYears[highlightedIndex.value];
      if (chosen) {
        chooseYear(chosen.year);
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
  () => props.currentYear,
  () => {
    closeMenu(false);
  },
);

watch(
  () => props.availableYears.length,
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
  <div ref="rootRef" class="year-selector" data-testid="year-selector">
    <button
      ref="triggerRef"
      type="button"
      class="year-trigger"
      :class="{ 'is-open': isOpen, 'is-navigating': isNavigating }"
      data-testid="year-trigger"
      :disabled="isDisabled"
      aria-haspopup="listbox"
      :aria-expanded="isOpen"
      :aria-controls="listboxId"
      aria-label="Выбрать доступный год Advent of Code"
      @click="toggleMenu"
      @keydown="onTriggerKeydown"
    >
      <span class="year-text">{{ triggerYearText }}</span>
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
      class="year-menu"
      :style="menuStyle"
      data-testid="year-dropdown-menu"
      @keydown="onTriggerKeydown"
    >
      <div class="menu-header">
        <span class="menu-title">Доступные годы</span>
        <span class="menu-count" data-testid="year-available-count">
          {{ availableYears.length }}
        </span>
      </div>

      <div
        :id="listboxId"
        ref="listRef"
        class="menu-list"
        role="listbox"
        aria-label="Доступные годы Advent of Code"
      >
        <div v-if="loading && availableYears.length === 0" class="menu-empty">
          Загрузка списка…
        </div>
        <div v-else-if="availableYears.length === 0" class="menu-empty">
          Нет доступных лет
        </div>
        <button
          v-for="(item, idx) in availableYears"
          v-else
          :key="item.year"
          type="button"
          role="option"
          class="year-option"
          :class="{
            'is-selected': item.year === currentYear,
            'is-highlighted': idx === highlightedIndex,
          }"
          :aria-selected="item.year === currentYear"
          :data-testid="`year-option-${item.year}`"
          @mouseenter="highlightedIndex = idx"
          @click="chooseYear(item.year)"
        >
          <span class="option-main">
            <span class="option-year">{{ item.year }}</span>
            <span class="option-era">{{ item.maxDays }} дн.</span>
          </span>

          <span class="option-meta">
            <span v-if="item.year === currentYear" class="option-check" aria-hidden="true">✓</span>
            <span
              v-if="item.stars !== null"
              class="option-stars"
              :class="
                item.stars >= item.maxStars
                  ? 'stars-gold'
                  : item.stars > 0
                    ? 'stars-amber'
                    : 'stars-muted'
              "
            >
              {{ item.stars }}/{{ item.maxStars }} ★
            </span>
          </span>
        </button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.year-selector {
  position: relative;
  display: inline-flex;
  align-items: center;
}

.year-trigger {
  display: inline-flex;
  align-items: center;
  gap: 0.22rem;
  padding: 0.2rem 0.45rem 0.2rem 0.55rem;
  border-radius: 999px 0 0 999px;
  border: none;
  background: transparent;
  color: var(--text-primary);
  font-size: var(--fs-meta);
  font-weight: 700;
  line-height: 1.35;
  white-space: nowrap;
  cursor: pointer;
  transition: background-color 120ms ease, color 120ms ease;
}

.year-trigger:hover:not(:disabled),
.year-trigger.is-open {
  background: var(--bg-hover);
}

.year-trigger:disabled {
  cursor: default;
  opacity: 0.85;
}

.year-text {
  font-size: var(--fs-meta);
  font-variant-numeric: tabular-nums;
  color: var(--text-primary);
}

.chevron {
  color: var(--text-muted);
  flex-shrink: 0;
  transition: transform 150ms ease, color 120ms ease;
}

.year-trigger:hover:not(:disabled) .chevron,
.year-trigger.is-open .chevron {
  color: var(--accent-emerald);
}

.chevron.rotated {
  transform: rotate(180deg);
}

.nav-dot {
  width: 7px;
  height: 7px;
  border-radius: 999px;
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

.year-menu {
  position: absolute;
  top: calc(100% + 6px);
  left: 0;
  width: 236px;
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
  gap: 0.18rem;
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

.year-option {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  width: 100%;
  padding: 0.42rem 0.55rem;
  border-radius: var(--radius-sm);
  border: 1px solid transparent;
  background: transparent;
  color: var(--text-primary);
  font-size: var(--fs-ui);
  text-align: left;
  cursor: pointer;
  transition: background-color 100ms ease, border-color 100ms ease;
}

.year-option.is-highlighted {
  background: var(--bg-hover);
  border-color: var(--border-subtle);
}

.year-option.is-selected {
  background: var(--accent-emerald-soft);
  border-color: var(--accent-emerald);
}

.option-main {
  display: flex;
  align-items: center;
  gap: 0.45rem;
}

.option-year {
  font-family: var(--font-mono);
  font-size: var(--fs-ui);
  font-weight: 700;
  font-variant-numeric: tabular-nums;
  color: var(--text-primary);
}

.option-era {
  font-size: var(--fs-meta);
  color: var(--text-muted);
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
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 600;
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
