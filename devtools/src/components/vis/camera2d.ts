import type { VisItemIR, VisSceneIR } from '@/core/domain/schemas';

export interface VisBBox {
  minX: number;
  minY: number;
  maxX: number;
  maxY: number;
}

export interface PlotMargins {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

export interface PlotViewport {
  width: number;
  height: number;
  margins: PlotMargins;
  plotLeft: number;
  plotTop: number;
  plotWidth: number;
  plotHeight: number;
}

export interface Camera2DState {
  centerX: number;
  centerY: number;
  scaleX: number;
  scaleY: number;
  yAxis: 'up' | 'down';
  isotropic: boolean;
}

export interface NiceAxisTicks {
  gridStep: number;
  labelStep: number;
  gridValues: number[];
  labelValues: Set<number>;
}

const MIN_SCALE = 1e-18;
const MAX_SCALE = 1e7;

export const DEFAULT_PLOT_MARGINS: PlotMargins = {
  left: 76,
  right: 22,
  top: 20,
  bottom: 36,
};

export function createPlotViewport(
  width: number,
  height: number,
  showAxes = true,
  customMargins?: Partial<PlotMargins>,
): PlotViewport {
  const safeW = Math.max(120, width);
  const safeH = Math.max(100, height);
  const base: PlotMargins = showAxes
    ? {
        left: safeW < 340 ? 58 : DEFAULT_PLOT_MARGINS.left,
        right: DEFAULT_PLOT_MARGINS.right,
        top: DEFAULT_PLOT_MARGINS.top,
        bottom: DEFAULT_PLOT_MARGINS.bottom,
      }
    : { left: 16, right: 16, top: 16, bottom: 16 };
  const margins: PlotMargins = { ...base, ...customMargins };
  return {
    width: safeW,
    height: safeH,
    margins,
    plotLeft: margins.left,
    plotTop: margins.top,
    plotWidth: Math.max(40, safeW - margins.left - margins.right),
    plotHeight: Math.max(40, safeH - margins.top - margins.bottom),
  };
}

/**
 * Evaluates whether a `VisItemIR` is visible at 1-based `stepIndex` under `VisCollector` rules:
 * - `bg` items (`item.bg === true || item.bornStep === 0`) persist across all steps.
 * - `once` and `clear()` set inclusive `untilStep` (`stepIndex <= item.untilStep`).
 * - When `accumulate === false`, foreground items only appear on `item.bornStep === stepIndex`.
 */
export function isItemVisibleAtStep(
  item: VisItemIR,
  stepIndex: number,
  accumulate: boolean,
  totalSteps: number,
): boolean {
  if (item.bg || item.bornStep === 0) {
    return true;
  }
  if (totalSteps <= 0) {
    return true;
  }
  const k = Math.max(1, Math.min(totalSteps, stepIndex));
  if (item.untilStep !== undefined && k > item.untilStep) {
    return false;
  }
  if (!accumulate) {
    return item.bornStep === k;
  }
  return item.bornStep <= k;
}

export function getVisibleItemsAtStep(
  scene: Pick<VisSceneIR, 'items' | 'steps' | 'accumulate'>,
  stepIndex: number,
  hiddenGroups?: ReadonlySet<string>,
): VisItemIR[] {
  const totalSteps = scene.steps.length;
  const out: VisItemIR[] = [];
  for (const item of scene.items) {
    if (!isItemVisibleAtStep(item, stepIndex, scene.accumulate, totalSteps)) {
      continue;
    }
    if (hiddenGroups && item.group && hiddenGroups.has(item.group)) {
      continue;
    }
    out.push(item);
  }
  return out;
}

export function createEmptyBBox(): VisBBox {
  return {
    minX: Number.POSITIVE_INFINITY,
    minY: Number.POSITIVE_INFINITY,
    maxX: Number.NEGATIVE_INFINITY,
    maxY: Number.NEGATIVE_INFINITY,
  };
}

export function isBBoxValid(box: VisBBox): boolean {
  return (
    Number.isFinite(box.minX) &&
    Number.isFinite(box.minY) &&
    Number.isFinite(box.maxX) &&
    Number.isFinite(box.maxY) &&
    box.minX <= box.maxX &&
    box.minY <= box.maxY
  );
}

export function expandBBoxPoint(box: VisBBox, x: number, y: number): void {
  if (!Number.isFinite(x) || !Number.isFinite(y)) return;
  if (x < box.minX) box.minX = x;
  if (x > box.maxX) box.maxX = x;
  if (y < box.minY) box.minY = y;
  if (y > box.maxY) box.maxY = y;
}

/**
 * Computes quadratic Bézier control point for curved arrows (`curve != 0`),
 * oriented consistently in world space.
 */
export function computeArrowControlPoint(
  from: readonly [number, number],
  to: readonly [number, number],
  curve: number,
): [number, number] {
  const mx = (from[0] + to[0]) * 0.5;
  const my = (from[1] + to[1]) * 0.5;
  const dx = to[0] - from[0];
  const dy = to[1] - from[1];
  // Perpendicular normal rotated +90 deg in standard math plane
  const nx = -dy;
  const ny = dx;
  return [mx + nx * curve, my + ny * curve];
}

export function evaluateQuadraticBezier(
  p0: readonly [number, number],
  ctrl: readonly [number, number],
  p2: readonly [number, number],
  t: number,
): [number, number] {
  const u = 1 - t;
  return [
    u * u * p0[0] + 2 * u * t * ctrl[0] + t * t * p2[0],
    u * u * p0[1] + 2 * u * t * ctrl[1] + t * t * p2[1],
  ];
}

export function expandBBoxWithItem(
  box: VisBBox,
  item: VisItemIR,
  opts?: {
    hasGridBase?: boolean;
    nodePositions?: ReadonlyMap<string, readonly [number, number]>;
  },
): void {
  const cellOffset = opts?.hasGridBase ? 0.5 : 0;
  switch (item.op) {
    case 'point':
      expandBBoxPoint(box, item.x, item.y);
      break;
    case 'points':
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        expandBBoxPoint(box, item.coords[i]!, item.coords[i + 1]!);
      }
      break;
    case 'segment':
    case 'measure':
      expandBBoxPoint(box, item.a[0], item.a[1]);
      expandBBoxPoint(box, item.b[0], item.b[1]);
      break;
    case 'midpoint':
      expandBBoxPoint(box, item.a[0], item.a[1]);
      expandBBoxPoint(box, item.b[0], item.b[1]);
      expandBBoxPoint(box, item.mid[0], item.mid[1]);
      break;
    case 'arrow': {
      expandBBoxPoint(box, item.from[0], item.from[1]);
      expandBBoxPoint(box, item.to[0], item.to[1]);
      if (item.curve && Math.abs(item.curve) > 1e-4) {
        const ctrl = computeArrowControlPoint(item.from, item.to, item.curve);
        const apex = evaluateQuadraticBezier(item.from, ctrl, item.to, 0.5);
        expandBBoxPoint(box, apex[0], apex[1]);
      }
      break;
    }
    case 'poly':
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        expandBBoxPoint(box, item.coords[i]!, item.coords[i + 1]!);
      }
      break;
    case 'rect':
      expandBBoxPoint(box, item.min[0], item.min[1]);
      expandBBoxPoint(box, item.max[0], item.max[1]);
      break;
    case 'grid':
      expandBBoxPoint(box, 0, 0);
      expandBBoxPoint(box, Math.max(1, item.w), Math.max(1, item.h));
      break;
    case 'cells':
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        const cx = item.coords[i]!;
        const cy = item.coords[i + 1]!;
        expandBBoxPoint(box, cx, cy);
        expandBBoxPoint(box, cx + 1, cy + 1);
      }
      break;
    case 'path':
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        expandBBoxPoint(box, item.coords[i]! + cellOffset, item.coords[i + 1]! + cellOffset);
      }
      break;
    case 'graph':
      if (opts?.nodePositions) {
        for (const key of item.nodes) {
          const p = opts.nodePositions.get(key);
          if (p) expandBBoxPoint(box, p[0], p[1]);
        }
      }
      break;
    case 'node': {
      const p = item.pos ?? opts?.nodePositions?.get(item.key);
      if (p) expandBBoxPoint(box, p[0], p[1]);
      break;
    }
    case 'edge': {
      const pu = opts?.nodePositions?.get(item.u);
      const pv = opts?.nodePositions?.get(item.v);
      if (pu) expandBBoxPoint(box, pu[0], pu[1]);
      if (pv) expandBBoxPoint(box, pv[0], pv[1]);
      break;
    }
    case 'chart':
    case 'intervals':
      break;
  }
}

/**
 * Computes auto-fit bounding box for visible items:
 * 1. Explicit `stepFocus` (`[minX, minY, maxX, maxY]`) wins if provided.
 * 2. Otherwise, foreground items (`!item.bg && item.bornStep > 0`) determine the bbox,
 *    excluding `bg=true` background items whenever foreground items exist.
 * 3. Falls back to `bg=true` items when no foreground geometry exists.
 */
export function computeAutoFitBBox(
  visibleItems: readonly VisItemIR[],
  opts?: {
    stepFocus?: readonly [number, number, number, number];
    hasGridBase?: boolean;
    nodePositions?: ReadonlyMap<string, readonly [number, number]>;
  },
): VisBBox {
  if (opts?.stepFocus) {
    const [x0, y0, x1, y1] = opts.stepFocus;
    return {
      minX: Math.min(x0, x1),
      minY: Math.min(y0, y1),
      maxX: Math.max(x0, x1),
      maxY: Math.max(y0, y1),
    };
  }

  const fgBox = createEmptyBBox();
  const allBox = createEmptyBBox();

  for (const item of visibleItems) {
    expandBBoxWithItem(allBox, item, opts);
    if (!item.bg && item.bornStep > 0) {
      expandBBoxWithItem(fgBox, item, opts);
    }
  }

  if (isBBoxValid(fgBox)) {
    return fgBox;
  }
  if (isBBoxValid(allBox)) {
    return allBox;
  }
  return { minX: -10, minY: -10, maxX: 10, maxY: 10 };
}

export function fitCameraToBBox(
  bbox: VisBBox,
  viewport: PlotViewport,
  opts: {
    scaleMode: '1:1' | 'auto';
    yAxis: 'up' | 'down';
    paddingRatio?: number;
  },
): Camera2DState {
  const valid = isBBoxValid(bbox) ? bbox : { minX: -10, minY: -10, maxX: 10, maxY: 10 };
  const centerX = (valid.minX + valid.maxX) * 0.5;
  const centerY = (valid.minY + valid.maxY) * 0.5;
  const rawSpanX = valid.maxX - valid.minX;
  const rawSpanY = valid.maxY - valid.minY;

  const pad = opts.paddingRatio ?? 0.16;
  const usableW = Math.max(24, viewport.plotWidth * (1 - pad * 2));
  const usableH = Math.max(24, viewport.plotHeight * (1 - pad * 2));
  const isotropic = opts.scaleMode === '1:1';

  if (isotropic) {
    let spanX = rawSpanX;
    let spanY = rawSpanY;
    if (spanX < 1e-9 && spanY < 1e-9) {
      spanX = 10;
      spanY = 10;
    } else if (spanX < 1e-9) {
      spanX = spanY;
    } else if (spanY < 1e-9) {
      spanY = spanX;
    }
    const s = clampScale(Math.min(usableW / spanX, usableH / spanY));
    return {
      centerX,
      centerY,
      scaleX: s,
      scaleY: s,
      yAxis: opts.yAxis,
      isotropic: true,
    };
  }

  const effSpanX = rawSpanX < 1e-9 ? 10 : rawSpanX;
  const effSpanY = rawSpanY < 1e-9 ? 10 : rawSpanY;
  return {
    centerX,
    centerY,
    scaleX: clampScale(usableW / effSpanX),
    scaleY: clampScale(usableH / effSpanY),
    yAxis: opts.yAxis,
    isotropic: false,
  };
}

function clampScale(s: number): number {
  if (!Number.isFinite(s) || s <= 0) return 1;
  return Math.max(MIN_SCALE, Math.min(MAX_SCALE, s));
}

export function worldToScreen(
  cam: Camera2DState,
  viewport: PlotViewport,
  wx: number,
  wy: number,
): [number, number] {
  const cx = viewport.plotLeft + viewport.plotWidth * 0.5;
  const cy = viewport.plotTop + viewport.plotHeight * 0.5;
  const sx = cx + (wx - cam.centerX) * cam.scaleX;
  const sy =
    cam.yAxis === 'up'
      ? cy - (wy - cam.centerY) * cam.scaleY
      : cy + (wy - cam.centerY) * cam.scaleY;
  return [sx, sy];
}

export function screenToWorld(
  cam: Camera2DState,
  viewport: PlotViewport,
  sx: number,
  sy: number,
): [number, number] {
  const cx = viewport.plotLeft + viewport.plotWidth * 0.5;
  const cy = viewport.plotTop + viewport.plotHeight * 0.5;
  const wx = cam.centerX + (sx - cx) / cam.scaleX;
  const wy =
    cam.yAxis === 'up'
      ? cam.centerY - (sy - cy) / cam.scaleY
      : cam.centerY + (sy - cy) / cam.scaleY;
  return [wx, wy];
}

export function getVisibleWorldBounds(cam: Camera2DState, viewport: PlotViewport): VisBBox {
  const [x0, y0] = screenToWorld(cam, viewport, viewport.plotLeft, viewport.plotTop);
  const [x1, y1] = screenToWorld(
    cam,
    viewport,
    viewport.plotLeft + viewport.plotWidth,
    viewport.plotTop + viewport.plotHeight,
  );
  return {
    minX: Math.min(x0, x1),
    minY: Math.min(y0, y1),
    maxX: Math.max(x0, x1),
    maxY: Math.max(y0, y1),
  };
}

export function panCameraByPixels(
  cam: Camera2DState,
  dxPx: number,
  dyPx: number,
): Camera2DState {
  return {
    ...cam,
    centerX: cam.centerX - dxPx / cam.scaleX,
    centerY:
      cam.yAxis === 'up'
        ? cam.centerY + dyPx / cam.scaleY
        : cam.centerY - dyPx / cam.scaleY,
  };
}

export function zoomCameraAtScreenPoint(
  cam: Camera2DState,
  viewport: PlotViewport,
  sx: number,
  sy: number,
  factor: number,
): Camera2DState {
  const [wx, wy] = screenToWorld(cam, viewport, sx, sy);
  const cx = viewport.plotLeft + viewport.plotWidth * 0.5;
  const cy = viewport.plotTop + viewport.plotHeight * 0.5;

  const nextScaleX = clampScale(cam.scaleX * factor);
  const nextScaleY = cam.isotropic ? nextScaleX : clampScale(cam.scaleY * factor);

  const nextCenterX = wx - (sx - cx) / nextScaleX;
  const nextCenterY =
    cam.yAxis === 'up'
      ? wy + (sy - cy) / nextScaleY
      : wy - (sy - cy) / nextScaleY;

  return {
    ...cam,
    centerX: nextCenterX,
    centerY: nextCenterY,
    scaleX: nextScaleX,
    scaleY: nextScaleY,
  };
}

export function easeOutCubic(t: number): number {
  const clamped = Math.max(0, Math.min(1, t));
  return 1 - Math.pow(1 - clamped, 3);
}

export function interpolateCamera(
  from: Camera2DState,
  to: Camera2DState,
  rawT: number,
): Camera2DState {
  const e = easeOutCubic(rawT);
  const scaleX = Math.exp(Math.log(from.scaleX) + (Math.log(to.scaleX) - Math.log(from.scaleX)) * e);
  const scaleY = to.isotropic
    ? scaleX
    : Math.exp(Math.log(from.scaleY) + (Math.log(to.scaleY) - Math.log(from.scaleY)) * e);
  return {
    centerX: from.centerX + (to.centerX - from.centerX) * e,
    centerY: from.centerY + (to.centerY - from.centerY) * e,
    scaleX,
    scaleY,
    yAxis: to.yAxis,
    isotropic: to.isotropic,
  };
}

/**
 * Picks a human-friendly `1 / 2 / 5 × 10^k` world interval near `rawStep`.
 */
export function computeNiceStep(rawStep: number): number {
  if (!Number.isFinite(rawStep) || rawStep <= 0) return 1;
  const exp = Math.floor(Math.log10(rawStep));
  const base = Math.pow(10, exp);
  const frac = rawStep / base;
  if (frac <= 1.5) return 1 * base;
  if (frac <= 3.5) return 2 * base;
  if (frac <= 7.5) return 5 * base;
  return 10 * base;
}

function snapTickValue(v: number, step: number): number {
  if (Math.abs(v) < step * 1e-9) return 0;
  const decimals = step < 1 ? Math.min(18, Math.ceil(-Math.log10(step)) + 2) : 0;
  return decimals > 0 ? Number(v.toFixed(decimals)) : Math.round(v);
}

export function computeNiceAxisTicks(
  minWorld: number,
  maxWorld: number,
  scalePxPerUnit: number,
  opts?: {
    targetGridPx?: number;
    minLabelPx?: number;
    forcedGridStep?: number;
  },
): NiceAxisTicks {
  const targetGridPx = opts?.targetGridPx ?? 72;
  const minLabelPx = opts?.minLabelPx ?? 64;
  const span = Math.max(1e-18, maxWorld - minWorld);
  const rawStep = targetGridPx / Math.max(MIN_SCALE, scalePxPerUnit);
  let gridStep = opts?.forcedGridStep ?? computeNiceStep(Math.min(span, rawStep) || rawStep);
  if (!Number.isFinite(gridStep) || gridStep <= 0) {
    gridStep = 1;
  }

  const maxLines = 200;
  let firstIdx = Math.ceil((minWorld - gridStep * 1e-9) / gridStep);
  let lastIdx = Math.floor((maxWorld + gridStep * 1e-9) / gridStep);
  let count = lastIdx - firstIdx + 1;
  if (count > maxLines && !opts?.forcedGridStep) {
    gridStep = computeNiceStep(span / 16);
    firstIdx = Math.ceil((minWorld - gridStep * 1e-9) / gridStep);
    lastIdx = Math.floor((maxWorld + gridStep * 1e-9) / gridStep);
    count = lastIdx - firstIdx + 1;
  }

  const safetySkip = count > maxLines ? Math.ceil(count / maxLines) : 1;
  const effectiveStep = gridStep * safetySkip;

  let labelStride = 1;
  if (effectiveStep * scalePxPerUnit < minLabelPx) {
    const ratio = minLabelPx / Math.max(1e-18, effectiveStep * scalePxPerUnit);
    if (ratio <= 2) labelStride = 2;
    else if (ratio <= 5) labelStride = 5;
    else labelStride = Math.ceil(ratio);
  }
  const labelStep = effectiveStep * labelStride;

  const gridValues: number[] = [];
  const labelValues = new Set<number>();

  for (let idx = firstIdx, visIdx = 0; idx <= lastIdx; idx += safetySkip, visIdx += 1) {
    const val = snapTickValue(idx * gridStep, gridStep);
    gridValues.push(val);
    const shouldLabel =
      safetySkip === 1
        ? ((idx % labelStride) + labelStride) % labelStride === 0
        : visIdx % labelStride === 0;
    if (shouldLabel) {
      labelValues.add(val);
    }
  }

  if (gridValues.length > 0 && labelValues.size === 0) {
    for (let i = 0; i < gridValues.length; i += labelStride) {
      labelValues.add(gridValues[i]!);
    }
  }

  return {
    gridStep,
    labelStep,
    gridValues,
    labelValues,
  };
}
