<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, useTemplateRef, watch } from 'vue';
import type { VisItemIR, VisSceneIR } from '@/core/domain/schemas';
import { computeNiceAxisTicks, getVisibleItemsAtStep } from './camera2d';
import { chartIndices, sampleIndices, MAX_CHART_MARKS } from './chartSampling';
import { formatTickNumber, formatVisNumber } from './format';
import {
  DEFAULT_GROUP_COLOR_TOKENS,
  getCanvasSurfacePalette,
  resolveVisColor,
  type VisThemeMode,
} from './palette';

const props = defineProps<{
  scene: VisSceneIR;
  currentStep: number;
  hiddenGroups: ReadonlySet<string>;
  theme: VisThemeMode;
}>();

const hostRef = useTemplateRef<HTMLDivElement>('host');
const width = ref(640);
const height = ref(280);

interface HoverCard {
  x: number;
  y: number;
  title: string;
  detail: string;
  group?: string;
}

const hoverCard = ref<HoverCard | null>(null);
let resizeObserver: ResizeObserver | null = null;

function syncSize(): void {
  const el = hostRef.value;
  if (!el) return;
  const rect = el.getBoundingClientRect();
  if (rect.width > 40 && rect.height > 40) {
    width.value = Math.round(rect.width);
    height.value = Math.round(rect.height);
  }
}

onMounted(() => {
  syncSize();
  if (typeof ResizeObserver !== 'undefined' && hostRef.value) {
    resizeObserver = new ResizeObserver(() => syncSize());
    resizeObserver.observe(hostRef.value);
  }
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
  resizeObserver = null;
});

const groupColorMap = computed(() => {
  const map = new Map<string, string>();
  props.scene.groups.forEach((g) => map.set(g.name, g.color));
  return map;
});

function colorForItem(item: VisItemIR, index: number) {
  const grpColor = item.group ? groupColorMap.value.get(item.group) : undefined;
  const fallback =
    DEFAULT_GROUP_COLOR_TOKENS[index % DEFAULT_GROUP_COLOR_TOKENS.length] ?? 'blue';
  return resolveVisColor(item.color || grpColor, props.theme, fallback);
}

const visibleItems = computed(() =>
  getVisibleItemsAtStep(props.scene, props.currentStep, props.hiddenGroups),
);

const chartItems = computed(() =>
  visibleItems.value.filter(
    (it): it is Extract<VisItemIR, { op: 'chart' }> => it.op === 'chart' && it.values.length > 0,
  ),
);

const intervalItems = computed(() =>
  visibleItems.value.filter(
    (it): it is Extract<VisItemIR, { op: 'intervals' }> =>
      it.op === 'intervals' && it.spans.length > 0,
  ),
);

const surface = computed(() => getCanvasSurfacePalette(props.theme));

const margins = { left: 72, right: 22, top: 22, bottom: 38 };
const plotWidth = computed(() => Math.max(80, width.value - margins.left - margins.right));
const plotHeight = computed(() => Math.max(60, height.value - margins.top - margins.bottom));

const hasBothModes = computed(
  () => chartItems.value.length > 0 && intervalItems.value.length > 0,
);
const SPLIT_GAP_PX = 36;
const chartPlotHeight = computed(() =>
  hasBothModes.value
    ? Math.max(48, Math.floor((plotHeight.value - SPLIT_GAP_PX) * 0.56))
    : plotHeight.value,
);
const intervalsPlotTop = computed(() =>
  hasBothModes.value ? margins.top + chartPlotHeight.value + SPLIT_GAP_PX : margins.top,
);
const intervalsPlotHeight = computed(() =>
  hasBothModes.value
    ? Math.max(36, plotHeight.value - chartPlotHeight.value - SPLIT_GAP_PX)
    : plotHeight.value,
);

const markBudget = computed(() => Math.min(MAX_CHART_MARKS, Math.max(2, Math.floor(plotWidth.value / 4))));

// ── 1D Chart Series Layout (bar / line / area) ──
const chartModel = computed(() => {
  const series = sampleIndices(chartItems.value.length, markBudget.value).map(i => chartItems.value[i]!);
  if (series.length === 0) return null;

  let maxLen = 0;
  let minVal = 0;
  let maxVal = 0;
  let first = true;

  for (const s of series) {
    if (s.values.length > maxLen) maxLen = s.values.length;
    for (const v of s.values) {
      if (!Number.isFinite(v)) continue;
      if (first) {
        minVal = Math.min(0, v);
        maxVal = Math.max(0, v);
        first = false;
      } else {
        if (v < minVal) minVal = v;
        if (v > maxVal) maxVal = v;
      }
    }
  }

  if (Math.abs(maxVal - minVal) < 1e-9) {
    maxVal = minVal + 10;
  } else {
    const pad = (maxVal - minVal) * 0.08;
    maxVal += pad;
    if (minVal < 0) minVal -= pad;
  }

  const pw = plotWidth.value;
  const ph = chartPlotHeight.value;
  const topY = margins.top;
  const scaleY = ph / Math.max(1e-9, maxVal - minVal);
  const yTicks = computeNiceAxisTicks(minVal, maxVal, scaleY, {
    targetGridPx: 54,
    minLabelPx: 42,
  });

  const valueToY = (v: number) => topY + ph - (v - minVal) * scaleY;
  const zeroY = valueToY(0);

  const barSeries = series.filter((s) => s.chartKind === 'bar');
  const barSeriesCount = Math.max(1, barSeries.length);
  const slotWidth = pw / Math.max(1, maxLen);

  // Pick labels from the first series that carries labels, else 0..N-1
  const primaryLabels = series.find((s) => s.labels && s.labels.length > 0)?.labels;
  const labelStride = Math.max(1, Math.ceil((maxLen * 56) / pw));
  const xLabels: Array<{ x: number; text: string }> = [];
  for (let i = 0; i < maxLen; i += labelStride) {
    const rawLbl = primaryLabels?.[i];
    xLabels.push({
      x: margins.left + (i + 0.5) * slotWidth,
      text: rawLbl !== undefined ? rawLbl : formatVisNumber(i),
    });
  }

  let barRank = 0;
  const renderedSeries = series.map((s, sIdx) => {
    const col = colorForItem(s, sIdx);
    const isNewlyBorn = props.scene.steps.length > 0 && s.bornStep === props.currentStep;

    const indices = chartIndices(s.values, Math.floor(markBudget.value / series.length));
    if (s.chartKind === 'bar') {
      const myRank = barRank++;
      const groupPad = Math.min(8, slotWidth * 0.18);
      const availW = Math.max(3, slotWidth - groupPad * 2);
      const barW = Math.max(2, availW / barSeriesCount - (barSeriesCount > 1 ? 2 : 0));
      const bars = indices.map((i) => {
        const v = s.values[i]!;
        const bx =
          margins.left +
          i * slotWidth +
          groupPad +
          myRank * (barW + (barSeriesCount > 1 ? 2 : 0));
        const vy = valueToY(v);
        const top = Math.min(vy, zeroY);
        const h = Math.max(1.5, Math.abs(zeroY - vy));
        const keyLbl = s.labels?.[i] ?? primaryLabels?.[i] ?? `#${i}`;
        return {
          x: bx,
          y: top,
          w: barW,
          h,
          val: v,
          keyLbl,
        };
      });
      return {
        kind: 'bar' as const,
        color: col,
        isNewlyBorn,
        label: s.label,
        group: s.group,
        bars,
      };
    }

    const pts = indices.map((i) => {
      const v = s.values[i]!;
      const px =
        maxLen === 1
          ? margins.left + pw * 0.5
          : margins.left + (i + 0.5) * slotWidth;
      const py = valueToY(v);
      const keyLbl = s.labels?.[i] ?? primaryLabels?.[i] ?? `#${i}`;
      return { x: px, y: py, val: v, keyLbl };
    });

    const linePath = pts
      .map((p, idx) => `${idx === 0 ? 'M' : 'L'}${p.x.toFixed(1)},${p.y.toFixed(1)}`)
      .join(' ');
    const areaPath =
      pts.length > 0
        ? `${linePath} L${pts[pts.length - 1]!.x.toFixed(1)},${zeroY.toFixed(1)} L${pts[0]!.x.toFixed(1)},${zeroY.toFixed(1)} Z`
        : '';

    return {
      kind: s.chartKind,
      color: col,
      isNewlyBorn,
      label: s.label,
      group: s.group,
      pts,
      linePath,
      areaPath,
    };
  });

  return {
    topY,
    height: ph,
    yTicks: yTicks.gridValues.map((v) => ({
      y: valueToY(v),
      text: yTicks.labelValues.has(v) ? formatTickNumber(v, yTicks.gridStep) : null,
    })),
    zeroY,
    xLabels,
    renderedSeries,
  };
});

// ── Multi-track 1D Intervals Layout ──
const intervalsModel = computed(() => {
  const items = sampleIndices(intervalItems.value.length, markBudget.value).map(i => intervalItems.value[i]!);
  if (items.length === 0) return null;

  let minX = Number.POSITIVE_INFINITY;
  let maxX = Number.NEGATIVE_INFINITY;
  const trackLabels = new Map<number, string | undefined>();

  for (const it of items) {
    if (!trackLabels.get(it.track)) trackLabels.set(it.track, it.label);
    for (const [a, b] of it.spans) {
      const lo = Math.min(a, b);
      const hi = Math.max(a, b);
      if (lo < minX) minX = lo;
      if (hi > maxX) maxX = hi;
    }
  }

  if (!Number.isFinite(minX) || !Number.isFinite(maxX)) {
    minX = 0;
    maxX = 10;
  } else if (Math.abs(maxX - minX) < 1e-9) {
    minX -= 5;
    maxX += 5;
  } else {
    const pad = (maxX - minX) * 0.05;
    minX -= pad;
    maxX += pad;
  }

  const tracks = Array.from(trackLabels.keys()).sort((a, b) => a - b);
  const trackIndex = new Map<number, number>();
  tracks.forEach((t, idx) => trackIndex.set(t, idx));

  const pw = plotWidth.value;
  const topY = intervalsPlotTop.value;
  const ph = intervalsPlotHeight.value;
  const scaleX = pw / Math.max(1e-9, maxX - minX);
  const xTicks = computeNiceAxisTicks(minX, maxX, scaleX, {
    targetGridPx: 88,
    minLabelPx: 92,
  });

  const xToScreen = (x: number) => margins.left + (x - minX) * scaleX;
  const trackBandH = ph / Math.max(1, tracks.length);
  const barH = Math.max(10, Math.min(24, trackBandH * 0.56));

  const trackRows = tracks.map((t, idx) => {
    const cy = topY + (idx + 0.5) * trackBandH;
    return {
      track: t,
      cy,
      label: trackLabels.get(t) || `Трек ${t}`,
    };
  });

  const segments: Array<{
    id: string;
    x: number;
    y: number;
    w: number;
    h: number;
    start: number;
    end: number;
    label?: string;
    group?: string;
    stroke: string;
    fill: string;
    isNewlyBorn: boolean;
  }> = [];

  items.forEach((it, itemIdx) => {
    const col = colorForItem(it, itemIdx);
    const tIdx = trackIndex.get(it.track) ?? 0;
    const cy = topY + (tIdx + 0.5) * trackBandH;
    const isNewlyBorn = props.scene.steps.length > 0 && it.bornStep === props.currentStep;

    for (const spanIdx of sampleIndices(it.spans.length, Math.floor(markBudget.value / items.length))) {
      const [a, b] = it.spans[spanIdx]!;
      const lo = Math.min(a, b);
      const hi = Math.max(a, b);
      const sx0 = xToScreen(lo);
      const sx1 = xToScreen(hi);
      segments.push({
        id: `${itemIdx}-${spanIdx}`,
        x: sx0,
        y: cy - barH * 0.5,
        w: Math.max(4, sx1 - sx0),
        h: barH,
        start: a,
        end: b,
        label: it.label,
        group: it.group,
        stroke: col.stroke,
        fill: col.fillSoft,
        isNewlyBorn,
      });
    }
  });

  return {
    topY,
    height: ph,
    xTicks: xTicks.gridValues.map((v) => ({
      x: xToScreen(v),
      text: xTicks.labelValues.has(v) ? formatTickNumber(v, xTicks.gridStep) : null,
    })),
    trackRows,
    segments,
  };
});

watch(
  [() => props.scene, () => props.currentStep, () => props.hiddenGroups],
  () => {
    hoverCard.value = null;
  },
);

function showHover(
  event: MouseEvent,
  title: string,
  detail: string,
  group?: string,
): void {
  const el = hostRef.value;
  if (!el) return;
  const rect = el.getBoundingClientRect();
  hoverCard.value = {
    x: Math.min(Math.max(12, event.clientX - rect.left + 12), Math.max(20, width.value - 220)),
    y: Math.max(8, event.clientY - rect.top - 42),
    title,
    detail,
    group,
  };
}

function clearHover(): void {
  hoverCard.value = null;
}
</script>

<template>
  <div
    ref="host"
    class="vis-chart-host"
    :style="{ backgroundColor: surface.canvasBg }"
    data-testid="vis-chart-1d"
    @mouseleave="clearHover"
  >
    <svg
      class="vis-chart-svg"
      :viewBox="`0 0 ${width} ${height}`"
      role="img"
      aria-label="Одномерная диаграмма и интервалы"
    >
      <rect
        v-if="!chartModel && !intervalsModel"
        :x="margins.left"
        :y="margins.top"
        :width="plotWidth"
        :height="plotHeight"
        :fill="surface.plotBg"
        :stroke="surface.gridBorder"
        stroke-width="1"
      />

      <!-- 1D Chart Mode -->
      <template v-if="chartModel">
        <rect
          :x="margins.left"
          :y="chartModel.topY"
          :width="plotWidth"
          :height="chartModel.height"
          :fill="surface.plotBg"
          :stroke="surface.gridBorder"
          stroke-width="1"
        />
        <g v-for="(tick, idx) in chartModel.yTicks" :key="`yt-${idx}`">
          <line
            :x1="margins.left"
            :x2="margins.left + plotWidth"
            :y1="tick.y"
            :y2="tick.y"
            :stroke="surface.gridLine"
            stroke-width="1"
          />
          <text
            v-if="tick.text !== null"
            :x="margins.left - 8"
            :y="tick.y + 4"
            text-anchor="end"
            class="vis-svg-tick"
            :fill="surface.tickText"
          >
            {{ tick.text }}
          </text>
        </g>

        <text
          v-for="(xl, idx) in chartModel.xLabels"
          :key="`xl-${idx}`"
          :x="xl.x"
          :y="chartModel.topY + chartModel.height + 20"
          text-anchor="middle"
          class="vis-svg-tick"
          :fill="surface.tickText"
        >
          {{ xl.text }}
        </text>

        <g v-for="(s, sIdx) in chartModel.renderedSeries" :key="`ser-${sIdx}`">
          <template v-if="s.kind === 'bar'">
            <rect
              v-for="(b, bIdx) in s.bars"
              :key="`bar-${bIdx}`"
              :x="b.x"
              :y="b.y"
              :width="b.w"
              :height="b.h"
              :fill="s.color.fillSoft"
              :stroke="s.color.stroke"
              :stroke-width="s.isNewlyBorn ? 2 : 1.25"
              rx="2"
              class="vis-interactive-shape"
              data-testid="vis-chart-bar"
              @mousemove="
                showHover(
                  $event,
                  `${s.label ? `${s.label} · ` : ''}${b.keyLbl}`,
                  `Значение: ${formatVisNumber(b.val)}`,
                  s.group,
                )
              "
            />
          </template>

          <template v-else>
            <path
              v-if="s.kind === 'area' && s.areaPath"
              :d="s.areaPath"
              :fill="s.color.fillSoft"
              stroke="none"
            />
            <path
              v-if="s.linePath"
              :d="s.linePath"
              fill="none"
              :stroke="s.color.stroke"
              :stroke-width="s.isNewlyBorn ? 2.6 : 2"
              stroke-linejoin="round"
              stroke-linecap="round"
              data-testid="vis-chart-line"
            />
            <circle
              v-for="(pt, pIdx) in s.pts"
              :key="`pt-${pIdx}`"
              :cx="pt.x"
              :cy="pt.y"
              :r="s.pts.length > 80 ? 2.5 : 4"
              :fill="s.color.stroke"
              class="vis-interactive-shape"
              @mousemove="
                showHover(
                  $event,
                  `${s.label ? `${s.label} · ` : ''}${pt.keyLbl}`,
                  `Значение: ${formatVisNumber(pt.val)}`,
                  s.group,
                )
              "
            />
          </template>
        </g>
      </template>

      <!-- 1D Intervals Mode -->
      <template v-if="intervalsModel">
        <rect
          :x="margins.left"
          :y="intervalsModel.topY"
          :width="plotWidth"
          :height="intervalsModel.height"
          :fill="surface.plotBg"
          :stroke="surface.gridBorder"
          stroke-width="1"
        />
        <g v-for="(tick, idx) in intervalsModel.xTicks" :key="`ix-${idx}`">
          <line
            :x1="tick.x"
            :x2="tick.x"
            :y1="intervalsModel.topY"
            :y2="intervalsModel.topY + intervalsModel.height"
            :stroke="surface.gridLine"
            stroke-width="1"
          />
          <text
            v-if="tick.text !== null"
            :x="tick.x"
            :y="intervalsModel.topY + intervalsModel.height + 20"
            text-anchor="middle"
            class="vis-svg-tick"
            :fill="surface.tickText"
          >
            {{ tick.text }}
          </text>
        </g>

        <g v-for="tr in intervalsModel.trackRows" :key="`tr-${tr.track}`">
          <line
            :x1="margins.left"
            :x2="margins.left + plotWidth"
            :y1="tr.cy"
            :y2="tr.cy"
            :stroke="surface.gridLine"
            stroke-dasharray="4 4"
          />
          <text
            :x="margins.left - 8"
            :y="tr.cy + 4"
            text-anchor="end"
            class="vis-svg-tick"
            :fill="surface.tickText"
          >
            {{ tr.label.slice(0, 9) }}
          </text>
        </g>

        <rect
          v-for="seg in intervalsModel.segments"
          :key="seg.id"
          :x="seg.x"
          :y="seg.y"
          :width="seg.w"
          :height="seg.h"
          :fill="seg.fill"
          :stroke="seg.stroke"
          :stroke-width="seg.isNewlyBorn ? 2.2 : 1.5"
          rx="4"
          class="vis-interactive-shape"
          data-testid="vis-interval-span"
          @mousemove="
            showHover(
              $event,
              seg.label || 'Интервал',
              `[${formatVisNumber(seg.start)} .. ${formatVisNumber(seg.end)}] (Δ = ${formatVisNumber(Math.abs(seg.end - seg.start))})`,
              seg.group,
            )
          "
        />
      </template>

      <text
        v-if="!chartModel && !intervalsModel"
        :x="width * 0.5"
        :y="height * 0.5"
        text-anchor="middle"
        class="vis-svg-tick"
        :fill="surface.tickText"
      >
        Нет данных на текущем шаге
      </text>
    </svg>

    <div
      v-if="hoverCard"
      class="vis-chart-tooltip"
      :style="{ transform: `translate3d(${hoverCard.x}px, ${hoverCard.y}px, 0)` }"
      data-testid="vis-chart-tooltip"
    >
      <div class="tt-title">{{ hoverCard.title }}</div>
      <div class="tt-detail">{{ hoverCard.detail }}</div>
      <div v-if="hoverCard.group" class="tt-group">{{ hoverCard.group }}</div>
    </div>
  </div>
</template>

<style scoped>
.vis-chart-host {
  position: relative;
  flex: 1;
  min-height: 160px;
  width: 100%;
  overflow: hidden;
}

.vis-chart-svg {
  display: block;
  width: 100%;
  height: 100%;
}

.vis-svg-tick {
  font-family: var(--font-mono);
  font-size: 12px;
  font-weight: 500;
}

.vis-interactive-shape {
  cursor: crosshair;
  transition: opacity 100ms ease;
}

.vis-interactive-shape:hover {
  opacity: 0.88;
}

.vis-chart-tooltip {
  position: absolute;
  left: 0;
  top: 0;
  pointer-events: none;
  z-index: 12;
  padding: 0.35rem 0.55rem;
  border-radius: 6px;
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  box-shadow: var(--shadow-sm);
  font-size: max(0.75rem, var(--fs-meta));
  line-height: 1.35;
}

.tt-title {
  font-weight: 700;
  font-size: max(0.75rem, var(--fs-meta));
}

.tt-detail {
  font-family: var(--font-mono);
  font-size: max(0.75rem, var(--fs-meta));
  color: var(--text-secondary);
}

.tt-group {
  font-size: max(0.75rem, var(--fs-meta));
  color: var(--text-muted);
}
</style>
