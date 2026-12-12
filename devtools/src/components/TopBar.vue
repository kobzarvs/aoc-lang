<script setup lang="ts">
import type { AvailableDay, AvailableYear, RawPuzzleSnapshot } from '@/core/domain/schemas';
import type { MockScenario } from '@/adapters/mockAocPageClient';
import DaySelector from './DaySelector.vue';
import YearSelector from './YearSelector.vue';

const props = withDefaults(
  defineProps<{
    snapshot: RawPuzzleSnapshot | null;
    availableYears: AvailableYear[];
    availableYearsLoading: boolean;
    navigatingToYear: number | null;
    availableDays: AvailableDay[];
    availableDaysLoading: boolean;
    navigatingToDay: number | null;
    blockName: string;
    theme: 'dark' | 'light';
    themePreference?: 'auto' | 'dark' | 'light';
    wasmReady: boolean;
    scenarios: MockScenario[];
    activeScenarioId: string | null;
  }>(),
  {
    themePreference: 'auto',
  },
);

const emit = defineEmits<{
  toggleTheme: [];
  copyRust: [];
  downloadRust: [];
  refreshPage: [];
  selectScenario: [id: string];
  selectYear: [year: number];
  selectDay: [day: number];
}>();

function onScenarioChange(event: Event): void {
  const select = event.target as HTMLSelectElement;
  emit('selectScenario', select.value);
}
</script>

<template>
  <header class="topbar" data-testid="studio-topbar">
    <div class="brand">
      <span class="brand-star" aria-hidden="true">★</span>
      <span class="brand-name">AoC Studio</span>
      <div
        v-if="snapshot?.year || availableYears.length > 0"
        class="event-picker"
        data-testid="day-badge"
      >
        <YearSelector
          :current-year="snapshot?.year ?? null"
          :available-years="availableYears"
          :loading="availableYearsLoading"
          :navigating-to-year="navigatingToYear"
          @select-year="emit('selectYear', $event)"
        />
        <span v-if="snapshot?.year" class="picker-sep" aria-hidden="true">{{ ' · ' }}</span>
        <DaySelector
          v-if="snapshot?.year"
          :year="snapshot.year"
          :current-day="snapshot.day"
          :max-days="snapshot.maxDays"
          :available-days="availableDays"
          :loading="availableDaysLoading"
          :navigating-to-day="navigatingToDay"
          @select-day="emit('selectDay', $event)"
        />
      </div>
      <span v-if="snapshot?.isPuzzlePage" class="title-text" :title="snapshot.title">
        {{ snapshot.title }}
      </span>
      <span
        v-if="snapshot?.isPuzzlePage"
        class="pill"
        :class="snapshot.stars === 2 ? 'pill-gold' : snapshot.stars === 1 ? 'pill-amber' : 'pill-muted'"
        data-testid="stars-badge"
      >
        {{ snapshot.stars === 2 ? '★★ Решено' : snapshot.stars === 1 ? '★ Часть 2 открыта' : '☆ 0★' }}
      </span>
    </div>

    <div class="actions">
      <label v-if="scenarios.length > 0" class="scenario-picker">
        <span class="sr-only">Сценарий AoC</span>
        <select
          class="select-control"
          data-testid="scenario-select"
          :value="activeScenarioId ?? ''"
          @change="onScenarioChange"
        >
          <option v-for="sc in scenarios" :key="sc.id" :value="sc.id">
            {{ sc.label }}
          </option>
        </select>
      </label>

      <span class="pill" :class="wasmReady ? 'pill-emerald' : 'pill-amber'" data-testid="wasm-status">
        {{ wasmReady ? 'WASM готов' : 'Загрузка WASM…' }}
      </span>

      <button
        type="button"
        class="btn btn-ghost"
        data-testid="copy-rust-btn"
        title="Скопировать проект в виде одного файла Rust"
        @click="emit('copyRust')"
      >
        Копировать {{ blockName }}.rs
      </button>

      <button
        type="button"
        class="btn btn-ghost"
        data-testid="download-rust-btn"
        title="Скачать проект в виде одного файла Rust"
        @click="emit('downloadRust')"
      >
        ↓ .rs
      </button>

      <button
        type="button"
        class="btn btn-ghost"
        title="Обновить состояние со страницы Advent of Code"
        @click="emit('refreshPage')"
      >
        ↻
      </button>

      <button
        type="button"
        class="btn btn-ghost"
        data-testid="theme-toggle-btn"
        :title="
          themePreference === 'auto'
            ? 'Автотема (как в DevTools/ОС) · нажмите для переключения'
            : themePreference === 'dark'
              ? 'Тёмная тема · нажмите для переключения'
              : 'Светлая тема · нажмите для переключения'
        "
        @click="emit('toggleTheme')"
      >
        {{
          themePreference === 'auto'
            ? '⚙ Авто'
            : themePreference === 'dark'
              ? '☾ Тёмная'
              : '☀ Светлая'
        }}
      </button>
    </div>
  </header>
</template>

<style scoped>
.topbar {
  position: relative;
  z-index: 100;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.75rem;
  padding: 0.5rem 0.85rem;
  background: var(--bg-surface);
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
  flex-wrap: wrap;
}

.brand {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  min-width: 0;
  flex-wrap: wrap;
}

.brand-star {
  color: var(--accent-gold);
  font-size: var(--fs-base);
  line-height: 1;
}

.brand-name {
  font-weight: 700;
  font-size: var(--fs-ui);
  letter-spacing: 0.01em;
  color: var(--text-primary);
}

.event-picker {
  display: inline-flex;
  align-items: center;
  border-radius: 999px;
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  transition: border-color 120ms ease, box-shadow 120ms ease;
}

.event-picker:hover,
.event-picker:focus-within {
  border-color: var(--accent-emerald);
}

.picker-sep {
  font-size: var(--fs-meta);
  color: var(--text-muted);
  user-select: none;
  padding: 0 0.05rem;
}

.title-text {
  font-size: var(--fs-ui);
  color: var(--text-secondary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  max-width: 240px;
}

.actions {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  flex-wrap: wrap;
}

.pill {
  display: inline-flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.2rem 0.55rem;
  border-radius: 999px;
  font-size: var(--fs-meta);
  font-weight: 600;
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  color: var(--text-secondary);
  white-space: nowrap;
}

.pill-gold {
  background: var(--accent-gold-soft);
  border-color: var(--accent-gold);
  color: var(--accent-gold);
}

.pill-amber {
  background: var(--accent-amber-soft);
  border-color: var(--accent-amber);
  color: var(--accent-amber);
}

.pill-emerald {
  background: var(--accent-emerald-soft);
  border-color: var(--accent-emerald);
  color: var(--accent-emerald);
}

.pill-muted {
  color: var(--text-muted);
}

.select-control {
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  padding: 0.25rem 0.5rem;
  font-size: var(--fs-meta);
  color: var(--text-primary);
  cursor: pointer;
}

.btn {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  padding: 0.28rem 0.6rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: var(--fs-meta);
  font-weight: 600;
  cursor: pointer;
  transition: background-color 120ms ease, border-color 120ms ease;
}

.btn:hover {
  background: var(--bg-hover);
  border-color: var(--border-strong);
}

.sr-only {
  position: absolute;
  width: 1px;
  height: 1px;
  padding: 0;
  margin: -1px;
  overflow: hidden;
  clip: rect(0, 0, 0, 0);
  border: 0;
}
</style>
