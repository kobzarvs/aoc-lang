<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type {
  PurifiedBrief,
  RawPuzzleSnapshot,
  TranslatedBlock,
  TranslationProgress,
} from '@/core/domain/schemas';
import { copyTextToClipboard, formatBriefForLlm } from '@/core/extractor/briefMarkdown';
import type { BriefViewMode } from '@/composables/useStudioState';

const props = withDefaults(
  defineProps<{
    snapshot: RawPuzzleSnapshot | null;
    brief: PurifiedBrief | null;
    viewMode: BriefViewMode;
    translationProgress: TranslationProgress;
    translatedBlocks: Record<string, TranslatedBlock>;
    translating: boolean;
    collapsed?: boolean;
  }>(),
  {
    collapsed: false,
  },
);

const emit = defineEmits<{
  setViewMode: [mode: BriefViewMode];
  activateTranslator: [];
  hoverBlock: [blockId: string | null];
  toggleCollapse: [];
  briefCopied: [payload: { mode: BriefViewMode; ok: boolean }];
}>();

const expandedLore = ref<Record<string, boolean>>({});
const hoveredBlockId = ref<string | null>(null);
const copied = ref(false);
let copyResetTimer: number | undefined;

const hasCopyableBrief = computed(
  () =>
    Boolean(
      props.snapshot?.isPuzzlePage &&
        props.brief &&
        props.brief.parts.some((part) => part.items.some((item) => item.kind === 'block')),
    ),
);

watch(
  () => [props.brief?.year, props.brief?.day, props.snapshot?.url],
  () => {
    expandedLore.value = {};
    hoveredBlockId.value = null;
    copied.value = false;
    window.clearTimeout(copyResetTimer);
  },
);

watch(
  () => props.viewMode,
  () => {
    copied.value = false;
    window.clearTimeout(copyResetTimer);
  },
);

async function onCopyBrief(): Promise<void> {
  if (!hasCopyableBrief.value || !props.brief) return;
  const markdown = formatBriefForLlm(props.brief, {
    viewMode: props.viewMode,
    translatedBlocks: props.translatedBlocks,
  });
  if (!markdown) return;

  const ok = await copyTextToClipboard(markdown);
  if (ok) {
    copied.value = true;
    window.clearTimeout(copyResetTimer);
    copyResetTimer = window.setTimeout(() => {
      copied.value = false;
    }, 1800);
  }
  emit('briefCopied', { mode: props.viewMode, ok });
}

onBeforeUnmount(() => {
  window.clearTimeout(copyResetTimer);
});

function onModeTabKeyDown(event: KeyboardEvent): void {
  const modes: BriefViewMode[] = ['ru', 'en'];
  const curIdx = modes.indexOf(props.viewMode);
  let nextIdx = -1;
  if (event.key === 'ArrowRight' || event.key === 'ArrowDown') {
    nextIdx = (curIdx + 1) % modes.length;
  } else if (event.key === 'ArrowLeft' || event.key === 'ArrowUp') {
    nextIdx = (curIdx - 1 + modes.length) % modes.length;
  } else if (event.key === 'Home') {
    nextIdx = 0;
  } else if (event.key === 'End') {
    nextIdx = modes.length - 1;
  }
  if (nextIdx >= 0) {
    event.preventDefault();
    const nextMode = modes[nextIdx]!;
    emit('setViewMode', nextMode);
    const parent = (event.currentTarget as HTMLElement | null)?.parentElement;
    const tabs = parent?.querySelectorAll<HTMLButtonElement>('[role="tab"]');
    tabs?.[nextIdx]?.focus();
  }
}

function toggleLore(id: string): void {
  expandedLore.value = {
    ...expandedLore.value,
    [id]: !expandedLore.value[id],
  };
}

function onBlockEnter(blockId: string): void {
  hoveredBlockId.value = blockId;
  emit('hoverBlock', blockId);
}

function onBlockLeave(): void {
  hoveredBlockId.value = null;
  emit('hoverBlock', null);
}

function roleBadge(role: string): string {
  switch (role) {
    case 'question':
      return 'Найти';
    case 'input-anchor':
      return 'Вход';
    case 'rule-intro':
      return 'Правило';
    default:
      return '';
  }
}

function loreLabel(role: string, count: number): string {
  if (role === 'fluff-epilogue') return `Сюжетный эпилог финального дня (${count} абз.)`;
  if (role === 'fluff-meta') return `Справка AoC о звёздах (${count} абз.)`;
  return `Эльфийский сюжет скрыт (${count} абз.)`;
}
</script>

<template>
  <section class="brief-pane" :class="{ 'is-collapsed': collapsed }" data-testid="brief-pane">
    <div class="pane-header" :class="{ 'is-collapsed': collapsed }">
      <button
        type="button"
        class="section-toggle"
        data-testid="toggle-section-brief"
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
        <span class="pane-title">Суть задачи без лора</span>
      </button>

      <div
        v-if="!collapsed"
        class="mode-switch"
        role="tablist"
        aria-label="Режим отображения условия"
      >
        <button
          type="button"
          role="tab"
          class="seg-btn"
          :class="{ active: viewMode === 'ru' }"
          :aria-selected="viewMode === 'ru'"
          :tabindex="viewMode === 'ru' ? 0 : -1"
          data-testid="mode-ru"
          @click="emit('setViewMode', 'ru')"
          @keydown="onModeTabKeyDown"
        >
          Суть RU
        </button>
        <button
          type="button"
          role="tab"
          class="seg-btn"
          :class="{ active: viewMode === 'en' }"
          :aria-selected="viewMode === 'en'"
          :tabindex="viewMode === 'en' ? 0 : -1"
          data-testid="mode-en"
          @click="emit('setViewMode', 'en')"
          @keydown="onModeTabKeyDown"
        >
          Чистый EN
        </button>
      </div>
    </div>

    <template v-if="!collapsed">
      <div class="translator-strip">
        <span class="engine-label">{{ translationProgress.engineLabel }}</span>
        <div class="strip-actions">
          <button
            v-if="translationProgress.availability === 'downloadable'"
            type="button"
            class="btn-mini"
            @click="emit('activateTranslator')"
          >
            Скачать пакет EN → RU
          </button>
          <span v-else-if="translating" class="engine-meta">Перевод…</span>
          <button
            v-if="hasCopyableBrief"
            type="button"
            class="btn-mini btn-copy-brief"
            :class="{ copied }"
            data-testid="copy-brief-btn"
            :title="
              viewMode === 'ru'
                ? 'Скопировать выжимку условия с примерами (RU, без эльфийского лора) в Markdown для чата с LLM'
                : 'Скопировать выжимку условия с примерами (EN, без эльфийского лора) в Markdown для чата с LLM'
            "
            @click="onCopyBrief"
          >
            <svg
              v-if="!copied"
              width="13"
              height="13"
              viewBox="0 0 16 16"
              fill="none"
              aria-hidden="true"
            >
              <rect
                x="5.25"
                y="2.25"
                width="8.5"
                height="10.5"
                rx="1.5"
                stroke="currentColor"
                stroke-width="1.4"
              />
              <path
                d="M3.75 5.25H3.5C2.81 5.25 2.25 5.81 2.25 6.5V12.5C2.25 13.19 2.81 13.75 3.5 13.75H9.5C10.19 13.75 10.75 13.19 10.75 12.5V12.25"
                stroke="currentColor"
                stroke-width="1.4"
                stroke-linecap="round"
              />
            </svg>
            <svg
              v-else
              width="13"
              height="13"
              viewBox="0 0 16 16"
              fill="none"
              aria-hidden="true"
            >
              <path
                d="M3.25 8.5L6.5 11.75L12.75 4.75"
                stroke="currentColor"
                stroke-width="1.7"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            <span>{{ copied ? 'Скопировано' : 'Копировать для LLM' }}</span>
          </button>
        </div>
      </div>

      <div v-if="!snapshot?.isPuzzlePage || !brief" class="empty-state">
        <p>
          Откройте страницу любого дня Advent of Code (<code>/YYYY/day/D</code>)<span
            v-if="snapshot?.year"
          >
            или выберите доступный день в выпадающем списке сверху</span
          >.
        </p>
        <p class="muted">
          Расширение автоматически очистит сюжетную воду, извлечёт примеры и подберёт алгоритмы для
          <code>aoc-lang</code>.
        </p>
      </div>

      <div v-else class="brief-scroll" data-testid="brief-body">
      <article v-for="part in brief.parts" :key="part.part" class="part-section">
        <div class="part-heading-row">
          <h2 class="part-heading">
            Часть {{ part.part }}
            <span v-if="part.part === 1 && snapshot.solvedAnswers.part1" class="solved-pill">
              ✓ {{ snapshot.solvedAnswers.part1 }}
            </span>
            <span v-if="part.part === 2 && snapshot.solvedAnswers.part2" class="solved-pill">
              ✓ {{ snapshot.solvedAnswers.part2 }}
            </span>
          </h2>
          <span v-if="part.hiddenLoreBlocks > 0" class="lore-stat">
            Скрыто лора: {{ part.hiddenLoreBlocks }}/{{ part.totalBlocks }}
          </span>
        </div>

        <template v-for="item in part.items" :key="item.kind === 'lore-group' ? item.id : item.block.id">
          <!-- Collapsed Lore Pill -->
          <div v-if="item.kind === 'lore-group'" class="lore-box" data-testid="lore-group">
            <button
              type="button"
              class="lore-toggle"
              :aria-expanded="Boolean(expandedLore[item.id])"
              @click="toggleLore(item.id)"
            >
              <span>🎭 {{ loreLabel(item.role, item.blocks.length) }}</span>
              <span class="lore-action">{{ expandedLore[item.id] ? 'Свернуть ▲' : 'Показать ▼' }}</span>
            </button>
            <div v-if="expandedLore[item.id]" class="lore-body">
              <template v-for="blk in item.blocks" :key="blk.id">
                <pre v-if="blk.tag === 'pre'" class="code-sample"><code v-html="blk.html" /></pre>
                <ul v-else-if="blk.tag === 'ul'" class="rule-list lore-list" v-html="blk.html" />
                <ol v-else-if="blk.tag === 'ol'" class="rule-list lore-list" v-html="blk.html" />
                <p v-else class="lore-para" v-html="blk.html" />
              </template>
            </div>
          </div>

          <!-- Kept Algorithmic Rule / Example / Question Block -->
          <div
            v-else
            class="rule-block"
            :class="[
              `role-${item.block.role}`,
              { 'is-hovered': hoveredBlockId === item.block.id },
            ]"
            :data-block-id="item.block.id"
            @mouseenter="onBlockEnter(item.block.id)"
            @mouseleave="onBlockLeave"
          >
            <span v-if="roleBadge(item.block.role)" class="role-tag">
              {{ roleBadge(item.block.role) }}
            </span>

            <pre v-if="item.block.tag === 'pre'" class="code-sample"><code v-html="item.block.html" /></pre>

            <ul
              v-else-if="item.block.tag === 'ul'"
              class="rule-list"
              v-html="
                viewMode === 'en'
                  ? item.block.html
                  : translatedBlocks[item.block.id]?.translatedHtml ?? item.block.html
              "
            />

            <ol
              v-else-if="item.block.tag === 'ol'"
              class="rule-list"
              v-html="
                viewMode === 'en'
                  ? item.block.html
                  : translatedBlocks[item.block.id]?.translatedHtml ?? item.block.html
              "
            />

            <p
              v-else
              class="rule-para"
              v-html="
                viewMode === 'en'
                  ? item.block.html
                  : translatedBlocks[item.block.id]?.translatedHtml ?? item.block.html
              "
            />

            <!-- Glossary hints when running in offline glossary mode -->
            <div
              v-if="
                viewMode !== 'en' &&
                translatedBlocks[item.block.id]?.engine === 'fallback-glossary' &&
                (translatedBlocks[item.block.id]?.glossaryHits.length ?? 0) > 0
              "
              class="glossary-row"
            >
              <span
                v-for="hit in translatedBlocks[item.block.id]!.glossaryHits"
                :key="hit.en"
                class="glossary-chip"
              >
                {{ hit.en }} → {{ hit.ru }}
              </span>
            </div>

            <!-- Preserved Easter egg tooltips -->
            <div v-if="item.block.easterEggs.length > 0" class="egg-row">
              <span v-for="(egg, idx) in item.block.easterEggs" :key="idx" class="egg-chip">
                🥚 «{{ egg.text }}»: {{ egg.title }}
              </span>
            </div>
          </div>
        </template>
      </article>
      </div>
    </template>
  </section>
</template>

<style scoped>
.brief-pane {
  display: flex;
  flex-direction: column;
  min-height: 0;
  flex: 1;
  background: var(--bg-surface);
  overflow: hidden;
}

.brief-pane.is-collapsed {
  flex: 0 0 auto;
}

.pane-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.4rem;
  padding: 0.35rem 0.65rem 0.35rem 0.4rem;
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border-subtle);
  flex-shrink: 0;
  min-height: 36px;
}

.pane-header:hover {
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

.pane-title {
  font-size: var(--fs-meta);
  font-weight: 700;
  letter-spacing: 0.03em;
  text-transform: uppercase;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.mode-switch {
  display: inline-flex;
  background: var(--bg-code);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  padding: 2px;
  gap: 2px;
}

.seg-btn {
  border: none;
  background: transparent;
  color: var(--text-muted);
  font-size: var(--fs-meta);
  font-weight: 600;
  padding: 0.22rem 0.55rem;
  border-radius: 4px;
  cursor: pointer;
}

.seg-btn.active {
  background: var(--accent-emerald-soft);
  color: var(--accent-emerald);
}

.translator-strip {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 0.45rem;
  padding: 0.35rem 0.75rem;
  background: var(--bg-elevated);
  border-bottom: 1px solid var(--border-subtle);
  font-size: var(--fs-meta);
  color: var(--text-muted);
}

.engine-label {
  font-size: var(--fs-meta);
  flex: 1 1 120px;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.engine-meta {
  font-size: var(--fs-meta);
  white-space: nowrap;
}

.strip-actions {
  display: inline-flex;
  align-items: center;
  gap: 0.4rem;
  flex-shrink: 0;
}

.btn-mini {
  display: inline-flex;
  align-items: center;
  gap: 0.32rem;
  padding: 0.2rem 0.55rem;
  border-radius: var(--radius-sm);
  border: 1px solid var(--accent-emerald);
  background: var(--accent-emerald-soft);
  color: var(--accent-emerald);
  font-size: var(--fs-meta);
  font-weight: 600;
  line-height: 1.25;
  white-space: nowrap;
  cursor: pointer;
  transition: background-color 120ms ease, border-color 120ms ease, color 120ms ease;
}

.btn-mini:hover {
  background: var(--btn-emerald-bg);
  border-color: var(--btn-emerald-bg);
  color: var(--btn-on-accent);
}

.btn-copy-brief {
  border-color: var(--border-strong);
  background: var(--bg-surface);
  color: var(--text-primary);
}

.btn-copy-brief:hover {
  border-color: var(--accent-sky);
  background: var(--accent-sky-soft);
  color: var(--accent-sky);
}

.btn-copy-brief.copied {
  border-color: var(--accent-emerald);
  background: var(--accent-emerald-soft);
  color: var(--accent-emerald);
}

.brief-scroll {
  flex: 1;
  overflow-y: auto;
  padding: 0.85rem;
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.empty-state {
  padding: 1.25rem;
  font-size: var(--fs-base);
  color: var(--text-secondary);
}

.muted {
  color: var(--text-muted);
  font-size: var(--fs-ui);
}

.part-section {
  display: flex;
  flex-direction: column;
  gap: 0.65rem;
}

.part-heading-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  border-bottom: 1px solid var(--border-subtle);
  padding-bottom: 0.35rem;
}

.part-heading {
  margin: 0;
  font-size: var(--fs-base);
  font-weight: 700;
  color: var(--accent-gold);
  display: inline-flex;
  align-items: center;
  gap: 0.5rem;
}

.solved-pill {
  font-size: var(--fs-meta);
  font-family: var(--font-mono);
  background: var(--accent-emerald-soft);
  color: var(--accent-emerald);
  border: 1px solid var(--accent-emerald);
  border-radius: 999px;
  padding: 0.1rem 0.5rem;
}

.lore-stat {
  font-size: var(--fs-meta);
  color: var(--text-muted);
}

.lore-box {
  border: 1px dashed var(--border-strong);
  border-radius: var(--radius-sm);
  background: var(--bg-elevated);
}

.lore-toggle {
  width: 100%;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
  background: transparent;
  border: none;
  padding: 0.45rem 0.7rem;
  color: var(--text-muted);
  font-size: var(--fs-meta);
  font-weight: 600;
  cursor: pointer;
  text-align: left;
}

.lore-toggle:hover {
  color: var(--text-primary);
}

.lore-action {
  color: var(--accent-sky);
  font-size: var(--fs-meta);
}

.lore-body {
  padding: 0.45rem 0.75rem 0.65rem;
  border-top: 1px dashed var(--border-subtle);
  color: var(--text-muted);
  font-size: var(--fs-ui);
}

.lore-para {
  margin: 0.35rem 0;
}

.rule-block {
  padding: 0.55rem 0.7rem;
  border-radius: var(--radius-sm);
  border: 1px solid transparent;
  background: var(--bg-elevated);
  transition: border-color 120ms ease, background-color 120ms ease;
}

.rule-block.is-hovered {
  border-color: var(--accent-gold);
}

.rule-block.role-question {
  background: var(--accent-gold-soft);
  border-color: var(--accent-gold);
}

.rule-block.role-input-anchor {
  border-left: 3px solid var(--accent-sky);
}

.role-tag {
  display: inline-block;
  margin-bottom: 0.25rem;
  padding: 0.08rem 0.45rem;
  border-radius: 4px;
  font-size: var(--fs-meta);
  font-weight: 700;
  background: var(--bg-surface);
  color: var(--accent-gold);
  border: 1px solid var(--border-subtle);
}

.rule-para {
  margin: 0;
  font-size: var(--fs-base);
  color: var(--text-primary);
  line-height: 1.55;
}

.rule-list {
  margin: 0;
  padding-left: 1.25rem;
  font-size: var(--fs-ui);
  color: var(--text-primary);
}

.rule-list :deep(li) {
  margin: 0.25rem 0;
}

.lore-list {
  color: var(--text-muted);
}

.brief-pane :deep(a) {
  color: var(--accent-sky);
  text-decoration: underline;
}

.code-sample {
  margin: 0;
}

.glossary-row,
.egg-row {
  display: flex;
  flex-wrap: wrap;
  gap: 0.35rem;
  margin-top: 0.45rem;
}

.glossary-chip {
  font-size: var(--fs-meta);
  padding: 0.12rem 0.45rem;
  border-radius: 4px;
  background: var(--accent-sky-soft);
  color: var(--accent-sky);
}

.egg-chip {
  font-size: var(--fs-meta);
  padding: 0.12rem 0.45rem;
  border-radius: 4px;
  background: var(--bg-surface);
  border: 1px solid var(--border-subtle);
  color: var(--text-muted);
}
</style>
