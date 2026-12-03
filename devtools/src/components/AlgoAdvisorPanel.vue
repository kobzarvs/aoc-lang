<script setup lang="ts">
import { ref } from 'vue';
import type { AlgoRecommendation, InputShape } from '@/core/domain/schemas';
import { AOCLANG_TEMPLATES, TEMPLATE_BY_ID } from '@/core/advisor/templates';

const props = withDefaults(
  defineProps<{
    inputShape: InputShape | null;
    recommendations: AlgoRecommendation[];
    expectsAsciiArt: boolean;
    collapsed?: boolean;
  }>(),
  {
    collapsed: false,
  },
);

const emit = defineEmits<{
  insertTemplate: [templateId: string];
  toggleCollapse: [];
}>();

const showAllTemplates = ref(false);

function templateTitle(id: string): string {
  return TEMPLATE_BY_ID.get(id)?.title ?? id;
}

function shortTemplateTitle(id: string): string {
  const full = templateTitle(id);
  return full.replace(/\s*\([^)]*\)\s*$/, '').trim() || id;
}
</script>

<template>
  <section class="advisor-panel" :class="{ 'is-collapsed': collapsed }" data-testid="algo-advisor">
    <div class="advisor-header" :class="{ 'is-collapsed': collapsed }">
      <button
        type="button"
        class="section-toggle"
        data-testid="toggle-section-advisor"
        :aria-expanded="!collapsed"
        @click="emit('toggleCollapse')"
      >
        <svg
          class="section-chevron"
          :class="{ expanded: !collapsed }"
          width="14"
          height="14"
          viewBox="0 0 14 14"
          fill="none"
          aria-hidden="true"
        >
          <path
            d="M5 3.25L9.25 7L5 10.75"
            stroke="currentColor"
            stroke-width="1.6"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
        <h3 class="advisor-title">Подбор алгоритма</h3>
        <span v-if="collapsed && recommendations.length > 0" class="collapsed-count">
          {{ recommendations.length }}
        </span>
      </button>

      <button
        v-if="!collapsed"
        type="button"
        class="btn-link"
        data-testid="toggle-all-templates"
        @click="showAllTemplates = !showAllTemplates"
      >
        {{ showAllTemplates ? 'Скрыть каталог' : `Все ${AOCLANG_TEMPLATES.length} шаблонов` }}
      </button>
    </div>

    <template v-if="!collapsed">
      <div v-if="inputShape" class="shape-strip" data-testid="input-shape">
      <span class="shape-chip">
        {{ inputShape.source === 'personal' ? 'Личный вход' : 'Пример' }}: {{ inputShape.lineCount }} стр.
      </span>
      <span v-if="inputShape.isRectangularGrid" class="shape-chip chip-emerald">
        Сетка {{ inputShape.gridWidth }}×{{ inputShape.gridHeight }}
        <template v-if="inputShape.gridCharset"> ({{ inputShape.gridCharset }})</template>
      </span>
      <span v-if="inputShape.isDigitGrid" class="shape-chip chip-gold">Цифровая карта</span>
      <span v-if="inputShape.maxAbsInt >= 1_000_000" class="shape-chip chip-amber">
        Числа до {{ inputShape.maxAbsInt.toLocaleString('ru-RU') }}
      </span>
      <span v-if="expectsAsciiArt" class="shape-chip chip-gold">
        🔤 Ожидаются буквы на сетке (g.show())
      </span>
    </div>

    <div v-if="showAllTemplates" class="all-templates-list" data-testid="all-templates-list">
      <div v-for="tpl in AOCLANG_TEMPLATES" :key="tpl.id" class="tpl-row">
        <div class="tpl-meta">
          <span class="tpl-cat">{{ tpl.category }}</span>
          <span class="tpl-name">{{ tpl.title }}</span>
        </div>
        <button
          type="button"
          class="btn-insert"
          :data-testid="`insert-tpl-${tpl.id}`"
          @click="emit('insertTemplate', tpl.id)"
        >
          Вставить
        </button>
      </div>
    </div>

    <div v-else class="cards">
      <article
        v-for="(rec, idx) in recommendations"
        :key="rec.archetypeId"
        class="algo-card"
        :class="{ primary: idx === 0 }"
        :data-testid="`algo-card-${rec.archetypeId}`"
      >
        <div class="card-top">
          <div class="card-title-wrap">
            <span class="rank-badge">#{{ idx + 1 }}</span>
            <h4 class="card-title">{{ rec.titleRu }}</h4>
          </div>
          <span class="conf-badge">{{ Math.round(rec.confidence * 100) }}%</span>
        </div>

        <p class="card-summary">{{ rec.summaryRu }}</p>

        <div class="signal-row">
          <span class="complexity-chip">{{ rec.complexity }}</span>
          <span v-for="sig in rec.whyMatchedRu" :key="sig" class="signal-chip">
            {{ sig }}
          </span>
        </div>

        <div class="calls-row">
          <code v-for="call in rec.aoclangCalls" :key="call" class="call-pill">{{ call }}</code>
        </div>

        <div class="trap-box">
          <span class="trap-label">Ловушка Part 2:</span>
          <span class="trap-text">{{ rec.part2TrapWarningRu }}</span>
        </div>

        <div class="card-actions">
          <button
            v-for="tplId in rec.templateIds.slice(0, 2)"
            :key="tplId"
            type="button"
            class="btn-insert"
            :data-testid="`insert-template-${tplId}`"
            :title="templateTitle(tplId)"
            @click="emit('insertTemplate', tplId)"
          >
            + Шаблон: {{ shortTemplateTitle(tplId) }}
          </button>
          <span class="refs-text">Задачи: {{ rec.exampleDays.slice(0, 3).join(', ') }}</span>
        </div>
      </article>
      </div>
    </template>
  </section>
</template>

<style scoped>
.advisor-panel {
  background: var(--bg-surface);
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.advisor-panel.is-collapsed {
  flex: 0 0 auto;
}

.advisor-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.4rem;
  padding: 0.35rem 0.65rem 0.35rem 0.4rem;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  flex-shrink: 0;
  min-height: 36px;
}

.advisor-header.is-collapsed {
  border-bottom-color: transparent;
}

.advisor-header:hover {
  background: var(--bg-hover);
}

.section-toggle {
  display: inline-flex;
  align-items: center;
  gap: 0.35rem;
  flex: 1;
  min-width: 0;
  padding: 0.15rem 0.25rem;
  border: none;
  background: transparent;
  color: var(--text-primary);
  text-align: left;
  cursor: pointer;
}

.section-chevron {
  color: var(--text-muted);
  flex-shrink: 0;
  transition: transform 140ms ease, color 120ms ease;
}

.section-chevron.expanded {
  transform: rotate(90deg);
}

.section-toggle:hover .section-chevron {
  color: var(--text-primary);
}

.advisor-title {
  margin: 0;
  font-size: var(--fs-meta);
  font-weight: 700;
  letter-spacing: 0.03em;
  text-transform: uppercase;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.collapsed-count {
  font-size: var(--fs-meta);
  font-family: var(--font-mono);
  font-weight: 600;
  color: var(--text-muted);
  background: var(--bg-code);
  border: 1px solid var(--border-subtle);
  border-radius: 999px;
  padding: 0.02rem 0.4rem;
  flex-shrink: 0;
}

.btn-link {
  border: none;
  background: transparent;
  color: var(--accent-sky);
  font-size: var(--fs-meta);
  font-weight: 600;
  cursor: pointer;
  padding: 0.15rem 0.35rem;
}

.btn-link:hover {
  text-decoration: underline;
}

.shape-strip {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  padding: 0.45rem 0.85rem;
  border-bottom: 1px solid var(--border-subtle);
  background: var(--bg-code);
}

.shape-chip {
  font-size: var(--fs-meta);
  padding: 0.12rem 0.48rem;
  border-radius: 999px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  color: var(--text-secondary);
}

.chip-emerald {
  border-color: var(--accent-emerald);
  background: var(--accent-emerald-soft);
  color: var(--accent-emerald);
}

.chip-gold {
  border-color: var(--accent-gold);
  background: var(--accent-gold-soft);
  color: var(--accent-gold);
}

.chip-amber {
  border-color: var(--accent-amber);
  background: var(--accent-amber-soft);
  color: var(--accent-amber);
}

.cards,
.all-templates-list {
  overflow-y: auto;
  padding: 0.65rem 0.85rem;
  display: flex;
  flex-direction: column;
  gap: 0.6rem;
}

.algo-card {
  padding: 0.65rem 0.75rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  display: flex;
  flex-direction: column;
  gap: 0.45rem;
}

.algo-card.primary {
  border-color: var(--accent-emerald);
}

.card-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.card-title-wrap {
  display: flex;
  align-items: center;
  gap: 0.45rem;
  min-width: 0;
}

.rank-badge {
  font-size: var(--fs-meta);
  font-weight: 700;
  color: var(--accent-emerald);
  background: var(--accent-emerald-soft);
  padding: 0.08rem 0.4rem;
  border-radius: 4px;
}

.card-title {
  margin: 0;
  font-size: var(--fs-ui);
  font-weight: 700;
  color: var(--text-primary);
}

.conf-badge {
  font-size: var(--fs-meta);
  font-weight: 700;
  font-family: var(--font-mono);
  color: var(--accent-gold);
}

.card-summary {
  margin: 0;
  font-size: var(--fs-ui);
  color: var(--text-secondary);
}

.signal-row,
.calls-row {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
}

.complexity-chip {
  font-family: var(--font-mono);
  font-size: var(--fs-meta);
  font-weight: 600;
  padding: 0.1rem 0.45rem;
  border-radius: 4px;
  background: var(--accent-sky-soft);
  color: var(--accent-sky);
}

.signal-chip {
  font-size: var(--fs-meta);
  padding: 0.1rem 0.45rem;
  border-radius: 4px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
  color: var(--text-secondary);
}

.call-pill {
  font-size: max(0.75rem, 0.75rem);
  color: var(--accent-emerald);
}

.trap-box {
  padding: 0.4rem 0.55rem;
  border-radius: 6px;
  background: var(--accent-amber-soft);
  border-left: 3px solid var(--accent-amber);
  font-size: var(--fs-meta);
  color: var(--text-primary);
}

.trap-label {
  font-weight: 700;
  color: var(--accent-amber);
  margin-right: 0.3rem;
}

.trap-text {
  font-size: var(--fs-meta);
}

.card-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0.45rem;
}

.btn-insert {
  padding: 0.25rem 0.6rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--btn-emerald-bg);
  background: var(--btn-emerald-bg);
  color: var(--btn-on-accent);
  font-size: var(--fs-meta);
  font-weight: 700;
  cursor: pointer;
  transition: background-color 120ms ease, border-color 120ms ease;
}

.btn-insert:hover {
  background: var(--btn-emerald-hover);
  border-color: var(--btn-emerald-hover);
  color: var(--btn-on-accent);
}

.refs-text {
  margin-left: auto;
  font-size: var(--fs-meta);
  font-family: var(--font-mono);
  color: var(--text-muted);
}

.tpl-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.6rem;
  padding: 0.45rem 0.6rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
}

.tpl-meta {
  display: flex;
  flex-direction: column;
  gap: 0.15rem;
  min-width: 0;
}

.tpl-cat {
  font-size: var(--fs-meta);
  color: var(--accent-gold);
  font-weight: 600;
}

.tpl-name {
  font-size: var(--fs-ui);
  color: var(--text-primary);
}
</style>
