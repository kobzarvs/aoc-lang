<script setup lang="ts">
import { computed } from 'vue';
import type { VisGroupIR } from '@/core/domain/schemas';
import { resolveVisColor, type VisThemeMode } from './palette';

const props = withDefaults(
  defineProps<{
    groups: VisGroupIR[];
    hiddenGroups: ReadonlySet<string>;
    caption?: string;
    theme: VisThemeMode;
  }>(),
  {
    caption: '',
  },
);

const emit = defineEmits<{
  toggleGroup: [groupName: string, solo: boolean];
  resetGroups: [];
}>();

const resolvedGroups = computed(() =>
  props.groups.map((g, idx) => ({
    name: g.name,
    hidden: props.hiddenGroups.has(g.name),
    swatch: resolveVisColor(g.color, props.theme, idx % 2 === 0 ? 'blue' : 'amber').stroke,
  })),
);

const hasHiddenGroup = computed(() => props.hiddenGroups.size > 0);
</script>

<template>
  <footer
    v-if="resolvedGroups.length > 0 || caption"
    class="vis-footer-bar"
    data-testid="vis-footer-bar"
  >
    <div v-if="resolvedGroups.length > 0" class="vis-legend-row" data-testid="vis-legend-row">
      <button
        v-for="grp in resolvedGroups"
        :key="grp.name"
        type="button"
        class="legend-pill"
        :class="{ 'is-hidden': grp.hidden }"
        :aria-pressed="!grp.hidden"
        :title="
          grp.hidden
            ? `Показать группу «${grp.name}» (Shift+клик — оставить только её)`
            : `Скрыть группу «${grp.name}» (Shift+клик — оставить только её)`
        "
        :data-testid="`vis-legend-group-${grp.name}`"
        @click="emit('toggleGroup', grp.name, $event.shiftKey || $event.altKey)"
      >
        <span
          class="legend-dot"
          :style="{ backgroundColor: grp.swatch }"
          aria-hidden="true"
        />
        <span class="legend-label">{{ grp.name }}</span>
      </button>

      <button
        v-if="hasHiddenGroup"
        type="button"
        class="legend-reset-btn"
        data-testid="vis-legend-reset"
        @click="emit('resetGroups')"
      >
        Показать все
      </button>
    </div>

    <div v-if="caption" class="vis-caption-row" data-testid="vis-caption-text">
      {{ caption }}
    </div>
  </footer>
</template>

<style scoped>
.vis-footer-bar {
  display: flex;
  flex-direction: column;
  gap: 0.3rem;
  padding: 0.42rem 0.7rem 0.48rem;
  border-top: 1px solid var(--border-subtle);
  background: var(--bg-surface);
  flex-shrink: 0;
}

.vis-legend-row {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.35rem 0.65rem;
}

.legend-pill {
  display: inline-flex;
  align-items: center;
  gap: 0.38rem;
  padding: 0.1rem 0.35rem;
  border-radius: 999px;
  border: 1px solid transparent;
  background: transparent;
  color: var(--text-secondary);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 500;
  line-height: 1.3;
  cursor: pointer;
  transition: opacity 120ms ease, background-color 120ms ease, border-color 120ms ease;
}

.legend-pill:hover {
  background: var(--bg-hover);
  border-color: var(--border-subtle);
  color: var(--text-primary);
}

.legend-pill.is-hidden {
  opacity: 0.42;
  text-decoration: line-through;
}

.legend-dot {
  width: 9px;
  height: 9px;
  border-radius: 999px;
  flex-shrink: 0;
}

.legend-label {
  font-size: max(0.75rem, var(--fs-meta));
  white-space: nowrap;
}

.legend-reset-btn {
  padding: 0.1rem 0.48rem;
  border-radius: 999px;
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  cursor: pointer;
}

.legend-reset-btn:hover {
  background: var(--bg-hover);
}

.vis-caption-row {
  font-family: var(--font-mono);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 500;
  color: var(--text-primary);
  line-height: 1.4;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
</style>
