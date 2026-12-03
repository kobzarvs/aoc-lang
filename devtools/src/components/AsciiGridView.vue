<script setup lang="ts">
import { computed } from 'vue';
import { detectAsciiGrid } from '@/core/domain/answer';

const props = defineProps<{
  output: string;
}>();

const grid = computed(() => detectAsciiGrid(props.output));
</script>

<template>
  <div v-if="grid" class="ascii-card" data-testid="ascii-grid-view">
    <div class="ascii-header">
      <span class="ascii-badge">🔤 ASCII-табло ({{ grid.width }}×{{ grid.height }})</span>
    </div>
    <div class="pixel-matrix" role="img" :aria-label="`ASCII матрица ${grid.width} на ${grid.height}`">
      <div v-for="(row, rIdx) in grid.rows" :key="rIdx" class="pixel-row">
        <span
          v-for="(ch, cIdx) in row.split('')"
          :key="cIdx"
          class="pixel-cell"
          :class="grid.onChars.has(ch) ? 'pixel-on' : 'pixel-off'"
        />
      </div>
    </div>
  </div>
</template>

<style scoped>
.ascii-card {
  margin-top: 0.5rem;
  padding: 0.6rem;
  border-radius: var(--radius-sm);
  background: var(--bg-code);
  border: 1px solid var(--accent-gold);
}

.ascii-header {
  margin-bottom: 0.45rem;
}

.ascii-badge {
  font-size: var(--fs-meta);
  font-weight: 600;
  color: var(--accent-gold);
}

.pixel-matrix {
  display: inline-flex;
  flex-direction: column;
  gap: 2px;
  padding: 6px;
  background: #070b10;
  border-radius: 4px;
  overflow-x: auto;
  max-width: 100%;
}

.pixel-row {
  display: flex;
  gap: 2px;
}

.pixel-cell {
  width: 7px;
  height: 7px;
  border-radius: 1px;
  flex: 0 0 7px;
}

.pixel-on {
  background: #ffd166;
  box-shadow: 0 0 4px rgba(255, 209, 102, 0.65);
}

.pixel-off {
  background: rgba(148, 163, 184, 0.14);
}
</style>
