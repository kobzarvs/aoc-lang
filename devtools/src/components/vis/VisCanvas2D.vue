<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  shallowRef,
  useTemplateRef,
  watch,
} from 'vue';
import type { VisItemIR, VisSceneIR } from '@/core/domain/schemas';
import {
  layoutBadges,
  type BadgeCandidate,
  type PlacedBadge,
} from './badgeLayout';
import {
  computeArrowControlPoint,
  computeAutoFitBBox,
  computeNiceAxisTicks,
  createPlotViewport,
  evaluateQuadraticBezier,
  fitCameraToBBox,
  getVisibleItemsAtStep,
  getVisibleWorldBounds,
  interpolateCamera,
  panCameraByPixels,
  screenToWorld,
  worldToScreen,
  zoomCameraAtScreenPoint,
  type Camera2DState,
  type PlotViewport,
} from './camera2d';
import {
  formatArrowDeltaLabel,
  formatMeasureLabel,
  formatPointCoords,
  formatTickNumber,
  formatVisNumber,
} from './format';
import { computeGraphPositions, resolveVisibleGraph } from './graphLayout';
import {
  DEFAULT_GROUP_COLOR_TOKENS,
  getCanvasSurfacePalette,
  resolveGridTileFill,
  resolveVisColor,
  type ResolvedVisColor,
  type VisThemeMode,
} from './palette';

const props = defineProps<{
  scene: VisSceneIR;
  currentStep: number;
  hiddenGroups: ReadonlySet<string>;
  theme: VisThemeMode;
}>();

interface HoverHit {
  screenX: number;
  screenY: number;
  worldX: number;
  worldY: number;
  label?: string;
  group?: string;
  bornStep: number;
  extra?: string;
}

const hostRef = useTemplateRef<HTMLDivElement>('host');
const canvasRef = useTemplateRef<HTMLCanvasElement>('canvas');

const hostWidth = ref(720);
const hostHeight = ref(420);
const isPanning = ref(false);
const userOverrodeCamera = ref(false);
const placedBadges = shallowRef<PlacedBadge[]>([]);
const hoverHit = ref<HoverHit | null>(null);

let cameraState: Camera2DState | null = null;
let animFromCam: Camera2DState | null = null;
let animToCam: Camera2DState | null = null;
let animStartTime = 0;
let animRafId: number | null = null;
let drawRafId: number | null = null;
let resizeObserver: ResizeObserver | null = null;
let panPointerId: number | null = null;
let lastPanX = 0;
let lastPanY = 0;

interface SpatialHoverTarget {
  sx: number;
  sy: number;
  wx: number;
  wy: number;
  radius: number;
  label?: string;
  group?: string;
  bornStep: number;
  extra?: string;
}
let hoverTargets: SpatialHoverTarget[] = [];

const CANVAS_MONO_FONT = '500 12px "JetBrains Mono", "Fira Code", ui-monospace, monospace';

const viewport = computed<PlotViewport>(() =>
  createPlotViewport(hostWidth.value, hostHeight.value, props.scene.kind !== 'graph'),
);

const groupColorMap = computed(() => {
  const map = new Map<string, string>();
  for (const g of props.scene.groups) {
    map.set(g.name, g.color);
  }
  return map;
});

const visibleItems = computed<VisItemIR[]>(() =>
  getVisibleItemsAtStep(props.scene, props.currentStep, props.hiddenGroups),
);

const hasGridBase = computed(() =>
  props.scene.items.some((it) => it.op === 'grid'),
);

const hasGraphItems = computed(
  () =>
    props.scene.kind === 'graph' ||
    props.scene.items.some(
      (it) => it.op === 'graph' || it.op === 'node' || it.op === 'edge',
    ),
);

const graphPositions = computed(() => hasGraphItems.value ? computeGraphPositions(props.scene.items) : null);
const graphLayout = computed(() =>
  graphPositions.value ? resolveVisibleGraph(graphPositions.value, visibleItems.value) : null,
);

const currentStepFocus = computed(() => {
  if (props.scene.steps.length === 0) return undefined;
  const idx = Math.max(0, Math.min(props.scene.steps.length - 1, props.currentStep - 1));
  return props.scene.steps[idx]?.focus;
});

function resolveItemColor(
  rawColor: string | undefined,
  groupName: string | undefined,
  fallbackIndex = 0,
): ResolvedVisColor {
  const groupToken = groupName ? groupColorMap.value.get(groupName) : undefined;
  const cycleToken =
    DEFAULT_GROUP_COLOR_TOKENS[fallbackIndex % DEFAULT_GROUP_COLOR_TOKENS.length] ?? 'blue';
  return resolveVisColor(rawColor || groupToken, props.theme, cycleToken);
}

function computeAutoCamera(): Camera2DState {
  const bbox = computeAutoFitBBox(visibleItems.value, {
    stepFocus: currentStepFocus.value,
    hasGridBase: hasGridBase.value,
    nodePositions: graphLayout.value?.positions,
  });
  return fitCameraToBBox(bbox, viewport.value, {
    scaleMode: props.scene.scale,
    yAxis: props.scene.yAxis,
    paddingRatio: 0.16,
  });
}

function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return true;
  }
  return window.matchMedia('(prefers-reduced-motion: reduce)').matches;
}

function cancelCameraAnimation(): void {
  if (animRafId !== null && typeof cancelAnimationFrame === 'function') {
    cancelAnimationFrame(animRafId);
  }
  animRafId = null;
  animFromCam = null;
  animToCam = null;
}

function camerasNearlyEqual(a: Camera2DState, b: Camera2DState): boolean {
  return (
    a.yAxis === b.yAxis &&
    a.isotropic === b.isotropic &&
    Math.abs(a.centerX - b.centerX) * a.scaleX < 0.75 &&
    Math.abs(a.centerY - b.centerY) * a.scaleY < 0.75 &&
    Math.abs(Math.log(a.scaleX / b.scaleX)) < 0.01 &&
    Math.abs(Math.log(a.scaleY / b.scaleY)) < 0.01
  );
}

function transitionToCamera(nextCam: Camera2DState, animate: boolean): void {
  cancelCameraAnimation();
  if (
    !animate ||
    !cameraState ||
    prefersReducedMotion() ||
    typeof requestAnimationFrame !== 'function' ||
    camerasNearlyEqual(cameraState, nextCam)
  ) {
    cameraState = nextCam;
    renderFrame();
    return;
  }

  animFromCam = { ...cameraState };
  animToCam = nextCam;
  animStartTime = performance.now();
  const DURATION_MS = 220;

  // Render frame 0 immediately so visible items & DOM badges update synchronously on step change
  renderFrame();

  const tick = (now: number) => {
    if (!animFromCam || !animToCam) return;
    const t = Math.min(1, (now - animStartTime) / DURATION_MS);
    cameraState = interpolateCamera(animFromCam, animToCam, t);
    renderFrame();
    if (t < 1) {
      animRafId = requestAnimationFrame(tick);
    } else {
      cameraState = animToCam;
      animRafId = null;
      animFromCam = null;
      animToCam = null;
    }
  };

  animRafId = requestAnimationFrame(tick);
}

function scheduleRender(): void {
  if (typeof requestAnimationFrame !== 'function') {
    renderFrame();
    return;
  }
  if (drawRafId !== null) return;
  drawRafId = requestAnimationFrame(() => {
    drawRafId = null;
    renderFrame();
  });
}

function drawArrowhead(
  ctx: CanvasRenderingContext2D,
  tipX: number,
  tipY: number,
  angleRad: number,
  color: string,
  headLen = 10,
): void {
  const spread = 0.44;
  ctx.save();
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.moveTo(tipX, tipY);
  ctx.lineTo(
    tipX - headLen * Math.cos(angleRad - spread),
    tipY - headLen * Math.sin(angleRad - spread),
  );
  ctx.lineTo(
    tipX - headLen * 0.72 * Math.cos(angleRad),
    tipY - headLen * 0.72 * Math.sin(angleRad),
  );
  ctx.lineTo(
    tipX - headLen * Math.cos(angleRad + spread),
    tipY - headLen * Math.sin(angleRad + spread),
  );
  ctx.closePath();
  ctx.fill();
  ctx.restore();
}

function renderFrame(): void {
  if (!cameraState) {
    cameraState = computeAutoCamera();
  }
  const cam = cameraState;
  const vp = viewport.value;
  const items = visibleItems.value;
  const gLayout = graphLayout.value;
  const surface = getCanvasSurfacePalette(props.theme);
  const plotRight = vp.plotLeft + vp.plotWidth;
  const plotBottom = vp.plotTop + vp.plotHeight;
  const hasSteps = props.scene.steps.length > 0;
  const cellCenterOffset = hasGridBase.value ? 0.5 : 0;

  // Identify target points so arrows stop cleanly at their outer ring
  const targetCoords: Array<[number, number]> = [];
  for (const it of items) {
    if (it.op === 'point' && it.target) {
      targetCoords.push(worldToScreen(cam, vp, it.x, it.y));
    }
  }

  const badgeCandidates: BadgeCandidate[] = [];
  const pointObstacles: Array<[number, number]> = [];
  const nextHoverTargets: SpatialHoverTarget[] = [];

  // Collect DOM badges & hover targets independently of Canvas2D context availability
  items.forEach((item, idx) => {
    const col = resolveItemColor(item.color, item.group, idx);
    const isBornNow = hasSteps && !item.bg && item.bornStep === props.currentStep;

    switch (item.op) {
      case 'point': {
        const [sx, sy] = worldToScreen(cam, vp, item.x, item.y);
        if (!item.bg) {
          pointObstacles.push([sx, sy]);
        }
        nextHoverTargets.push({
          sx,
          sy,
          wx: item.x,
          wy: item.y,
          radius: item.target ? 15 : 10,
          label: item.label,
          group: item.group,
          bornStep: item.bornStep,
        });

        if (item.axes) {
          badgeCandidates.push({
            id: `axis-x-${idx}`,
            text: formatVisNumber(item.x),
            anchorX: sx,
            anchorY: plotBottom,
            variant: 'axis-x',
            priority: 120,
            strokeColor: col.stroke,
            solidBg: col.solidPillBg,
            solidFg: col.solidPillFg,
          });
          badgeCandidates.push({
            id: `axis-y-${idx}`,
            text: formatVisNumber(item.y),
            anchorX: vp.plotLeft,
            anchorY: sy,
            variant: 'axis-y',
            priority: 120,
            strokeColor: col.stroke,
            solidBg: col.solidPillBg,
            solidFg: col.solidPillFg,
          });
        }

        const showCoords = item.coords ?? Boolean(item.target);
        const trimmedLbl = item.label?.trim() ?? '';
        let badgeText = '';
        if (trimmedLbl && showCoords) {
          badgeText = `${trimmedLbl} ${formatPointCoords(item.x, item.y)}`;
        } else if (trimmedLbl) {
          badgeText = trimmedLbl;
        } else if (showCoords) {
          badgeText = formatPointCoords(item.x, item.y);
        }

        if (badgeText) {
          badgeCandidates.push({
            id: `pt-${idx}`,
            text: badgeText,
            anchorX: sx,
            anchorY: sy,
            variant: item.target ? 'target' : 'point',
            priority: item.target ? 110 : isBornNow ? 92 : 65,
            strokeColor: col.stroke,
            solidBg: col.solidPillBg,
            solidFg: col.solidPillFg,
            preferDir: item.target ? [1, 0] : [1, 0.7],
          });
        }
        break;
      }

      case 'points': {
        // Sample hover targets for visible foreground points (capped so hover stays O(1))
        const maxHoverPts = item.bg ? 400 : 2500;
        const totalPts = Math.floor(item.coords.length / 2);
        const stride = Math.max(1, Math.ceil(totalPts / maxHoverPts));
        for (let i = 0; i < totalPts; i += stride) {
          const wx = item.coords[i * 2]!;
          const wy = item.coords[i * 2 + 1]!;
          const [sx, sy] = worldToScreen(cam, vp, wx, wy);
          if (sx >= vp.plotLeft && sx <= plotRight && sy >= vp.plotTop && sy <= plotBottom) {
            nextHoverTargets.push({
              sx,
              sy,
              wx,
              wy,
              radius: 8,
              group: item.group,
              bornStep: item.bornStep,
            });
          }
        }
        break;
      }

      case 'midpoint': {
        const [mx, my] = worldToScreen(cam, vp, item.mid[0], item.mid[1]);
        pointObstacles.push([mx, my]);
        nextHoverTargets.push({
          sx: mx,
          sy: my,
          wx: item.mid[0],
          wy: item.mid[1],
          radius: 10,
          label: item.label,
          group: item.group,
          bornStep: item.bornStep,
        });
        if (item.label.trim()) {
          badgeCandidates.push({
            id: `mid-${idx}`,
            text: item.label.trim(),
            anchorX: mx,
            anchorY: my,
            variant: 'callout',
            priority: isBornNow ? 95 : 82,
            strokeColor: col.stroke,
            solidBg: col.solidPillBg,
            solidFg: col.solidPillFg,
            preferDir: [0.5, -1],
          });
        }
        break;
      }

      case 'arrow': {
        const lbl = formatArrowDeltaLabel(item.from, item.to, item.label, item.delta);
        if (lbl) {
          let anchorWorld: [number, number];
          let preferDir: [number, number] = [0, -1];
          if (item.curve && Math.abs(item.curve) > 1e-4) {
            const ctrl = computeArrowControlPoint(item.from, item.to, item.curve);
            anchorWorld = evaluateQuadraticBezier(item.from, ctrl, item.to, 0.5);
            const [s0x, s0y] = worldToScreen(cam, vp, item.from[0], item.from[1]);
            const [s1x, s1y] = worldToScreen(cam, vp, item.to[0], item.to[1]);
            const [ax, ay] = worldToScreen(cam, vp, anchorWorld[0], anchorWorld[1]);
            const midSx = (s0x + s1x) * 0.5;
            const midSy = (s0y + s1y) * 0.5;
            const ndx = ax - midSx;
            const ndy = ay - midSy;
            const nLen = Math.hypot(ndx, ndy);
            if (nLen > 1) {
              preferDir = [ndx / nLen, ndy / nLen];
            }
          } else {
            anchorWorld = [
              (item.from[0] + item.to[0]) * 0.5,
              (item.from[1] + item.to[1]) * 0.5,
            ];
            preferDir = [1, 0];
          }
          const [ax, ay] = worldToScreen(cam, vp, anchorWorld[0], anchorWorld[1]);
          badgeCandidates.push({
            id: `arr-${idx}`,
            text: lbl,
            anchorX: ax,
            anchorY: ay,
            variant: 'callout',
            priority: isBornNow ? 96 : 84,
            strokeColor: col.stroke,
            solidBg: col.solidPillBg,
            solidFg: col.solidPillFg,
            preferDir,
          });
        }
        break;
      }

      case 'measure': {
        const lbl = formatMeasureLabel(item.a, item.b, item.label);
        const mx = (item.a[0] + item.b[0]) * 0.5;
        const my = (item.a[1] + item.b[1]) * 0.5;
        const [sx, sy] = worldToScreen(cam, vp, mx, my);
        badgeCandidates.push({
          id: `meas-${idx}`,
          text: lbl,
          anchorX: sx,
          anchorY: sy,
          variant: 'measure',
          priority: 105,
          strokeColor: col.stroke,
          solidBg: col.solidPillBg,
          solidFg: col.solidPillFg,
          preferDir: [0, 1],
        });
        break;
      }

      case 'segment': {
        if (item.label?.trim()) {
          const [sx, sy] = worldToScreen(
            cam,
            vp,
            (item.a[0] + item.b[0]) * 0.5,
            (item.a[1] + item.b[1]) * 0.5,
          );
          badgeCandidates.push({
            id: `seg-${idx}`,
            text: item.label.trim(),
            anchorX: sx,
            anchorY: sy,
            variant: 'callout',
            priority: 76,
            strokeColor: col.stroke,
            solidBg: col.solidPillBg,
            solidFg: col.solidPillFg,
            preferDir: [0, -1],
          });
        }
        break;
      }

      case 'rect': {
        if (item.label?.trim()) {
          const [sx, sy] = worldToScreen(
            cam,
            vp,
            (item.min[0] + item.max[0]) * 0.5,
            (item.min[1] + item.max[1]) * 0.5,
          );
          badgeCandidates.push({
            id: `rect-${idx}`,
            text: item.label.trim(),
            anchorX: sx,
            anchorY: sy,
            variant: 'callout',
            priority: 72,
            strokeColor: col.stroke,
            solidBg: col.solidPillBg,
            solidFg: col.solidPillFg,
          });
        }
        break;
      }

      case 'poly':
      case 'path':
      case 'cells': {
        if (item.label?.trim() && item.coords.length >= 2) {
          const midPair = Math.floor(item.coords.length / 4) * 2;
          const off = item.op === 'cells' ? 0.5 : item.op === 'path' ? cellCenterOffset : 0;
          const wx = item.coords[midPair]! + off;
          const wy = item.coords[midPair + 1]! + off;
          const [sx, sy] = worldToScreen(cam, vp, wx, wy);
          badgeCandidates.push({
            id: `${item.op}-${idx}`,
            text: item.label.trim(),
            anchorX: sx,
            anchorY: sy,
            variant: item.op === 'cells' && item.target ? 'target' : 'callout',
            priority: 78,
            strokeColor: col.stroke,
            solidBg: col.solidPillBg,
            solidFg: col.solidPillFg,
          });
        }
        if (item.op === 'cells') {
          for (let i = 0; i + 1 < item.coords.length && i < 600; i += 2) {
            const cx = item.coords[i]!;
            const cy = item.coords[i + 1]!;
            const [sx, sy] = worldToScreen(cam, vp, cx + 0.5, cy + 0.5);
            nextHoverTargets.push({
              sx,
              sy,
              wx: cx,
              wy: cy,
              radius: Math.max(8, cam.scaleX * 0.5),
              label: item.label,
              group: item.group,
              bornStep: item.bornStep,
            });
          }
        }
        break;
      }

      default:
        break;
    }
  });

  if (gLayout) {
    const nodeCount = gLayout.nodes.length;
    const hoverStride = nodeCount > 2500 ? Math.ceil(nodeCount / 2500) : 1;
    const collectObstacles = nodeCount <= 2000;
    const collectNodeBadges = nodeCount <= 400;

    gLayout.nodes.forEach((nd, idx) => {
      const [sx, sy] = worldToScreen(cam, vp, nd.x, nd.y);
      if (collectObstacles) {
        pointObstacles.push([sx, sy]);
      }
      if (idx % hoverStride === 0 || nd.target) {
        if (sx >= vp.plotLeft - 16 && sx <= plotRight + 16 && sy >= vp.plotTop - 16 && sy <= plotBottom + 16) {
          nextHoverTargets.push({
            sx,
            sy,
            wx: nd.x,
            wy: nd.y,
            radius: nodeCount > 2000 ? 8 : 16,
            label: nd.label !== nd.key ? `${nd.key}: ${nd.label}` : nd.key,
            group: nd.group,
            bornStep: nd.bornStep,
          });
        }
      }
      if ((collectNodeBadges && nd.label.length > 3) || nd.target) {
        const col = resolveItemColor(nd.color, nd.group, idx);
        badgeCandidates.push({
          id: `gnode-${nd.key}`,
          text: nd.label,
          anchorX: sx,
          anchorY: sy,
          variant: nd.target ? 'target' : 'point',
          priority: nd.target ? 108 : 74,
          strokeColor: col.stroke,
          solidBg: col.solidPillBg,
          solidFg: col.solidPillFg,
          preferDir: [0, -1],
        });
      }
    });

    if (gLayout.edges.length <= 400) {
      gLayout.edges.forEach((ed, idx) => {
        if (!ed.label) return;
        const pu = gLayout.positions.get(ed.u);
        const pv = gLayout.positions.get(ed.v);
        if (!pu || !pv) return;
        const col = resolveItemColor(ed.color, ed.group, idx);
        const anchor =
          Math.abs(ed.curve) > 1e-4
            ? evaluateQuadraticBezier(pu, computeArrowControlPoint(pu, pv, ed.curve), pv, 0.5)
            : ([(pu[0] + pv[0]) * 0.5, (pu[1] + pv[1]) * 0.5] as [number, number]);
        const [sx, sy] = worldToScreen(cam, vp, anchor[0], anchor[1]);
        badgeCandidates.push({
          id: `gedge-${idx}`,
          text: ed.label,
          anchorX: sx,
          anchorY: sy,
          variant: 'callout',
          priority: 75,
          strokeColor: col.stroke,
          solidBg: col.solidPillBg,
          solidFg: col.solidPillFg,
        });
      });
    }
  }

  hoverTargets = nextHoverTargets;
  placedBadges.value = layoutBadges(badgeCandidates, vp, pointObstacles);

  // Layer 1: HiDPI Canvas2D Rendering
  const canvasEl = canvasRef.value;
  if (!canvasEl) return;
  let ctx: CanvasRenderingContext2D | null = null;
  try {
    ctx = canvasEl.getContext('2d');
  } catch {
    ctx = null;
  }
  if (!ctx) return;

  const dpr = typeof window !== 'undefined' ? Math.max(1, window.devicePixelRatio || 1) : 1;
  const targetPxW = Math.max(1, Math.round(vp.width * dpr));
  const targetPxH = Math.max(1, Math.round(vp.height * dpr));
  if (canvasEl.width !== targetPxW || canvasEl.height !== targetPxH) {
    canvasEl.width = targetPxW;
    canvasEl.height = targetPxH;
  }

  ctx.save();
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

  // Outer canvas gutter + inner plot area
  ctx.fillStyle = surface.canvasBg;
  ctx.fillRect(0, 0, vp.width, vp.height);
  ctx.fillStyle = surface.plotBg;
  ctx.fillRect(vp.plotLeft, vp.plotTop, vp.plotWidth, vp.plotHeight);

  const worldBounds = getVisibleWorldBounds(cam, vp);
  let xTicks: ReturnType<typeof computeNiceAxisTicks> | null = null;
  let yTicks: ReturnType<typeof computeNiceAxisTicks> | null = null;

  if (props.scene.kind !== 'graph') {
    xTicks = computeNiceAxisTicks(worldBounds.minX, worldBounds.maxX, cam.scaleX, {
      targetGridPx: 70,
      minLabelPx: 102,
    });
    yTicks = computeNiceAxisTicks(worldBounds.minY, worldBounds.maxY, cam.scaleY, {
      targetGridPx: 70,
      minLabelPx: 48,
      forcedGridStep: cam.isotropic ? xTicks.gridStep : undefined,
    });

    if (props.scene.showGrid) {
      ctx.save();
      ctx.beginPath();
      ctx.rect(vp.plotLeft, vp.plotTop, vp.plotWidth, vp.plotHeight);
      ctx.clip();

      ctx.strokeStyle = surface.gridLine;
      ctx.lineWidth = 1;
      ctx.beginPath();
      for (const gx of xTicks.gridValues) {
        const [sx] = worldToScreen(cam, vp, gx, 0);
        const crispX = Math.round(sx) + 0.5;
        ctx.moveTo(crispX, vp.plotTop);
        ctx.lineTo(crispX, plotBottom);
      }
      for (const gy of yTicks.gridValues) {
        const [, sy] = worldToScreen(cam, vp, 0, gy);
        const crispY = Math.round(sy) + 0.5;
        ctx.moveTo(vp.plotLeft, crispY);
        ctx.lineTo(plotRight, crispY);
      }
      ctx.stroke();
      ctx.restore();
    }
  }

  // Clip geometry to plot rect
  ctx.save();
  ctx.beginPath();
  ctx.rect(vp.plotLeft, vp.plotTop, vp.plotWidth, vp.plotHeight);
  ctx.clip();

  // Pass 1: Base Grid tiles (`op: 'grid'`) — stride-aggregated below 2px/cell, run-merged & cached
  const plotCenterX = vp.plotLeft + vp.plotWidth * 0.5;
  const plotCenterY = vp.plotTop + vp.plotHeight * 0.5;
  const yUp = cam.yAxis === 'up';
  const gridColToX = (col: number) => plotCenterX + (col - cam.centerX) * cam.scaleX;
  const gridRowSpanToY = (row: number, spanRows: number) =>
    yUp
      ? plotCenterY - (row + spanRows - cam.centerY) * cam.scaleY
      : plotCenterY + (row - cam.centerY) * cam.scaleY;

  for (const item of items) {
    if (item.op !== 'grid' || item.w <= 0 || item.h <= 0) continue;
    const minCol = Math.max(0, Math.floor(worldBounds.minX));
    const maxCol = Math.min(item.w - 1, Math.ceil(worldBounds.maxX));
    const minRow = Math.max(0, Math.floor(worldBounds.minY));
    const maxRow = Math.min(item.h - 1, Math.ceil(worldBounds.maxY));
    if (minCol > maxCol || minRow > maxRow) continue;

    const cellW = cam.scaleX;
    const cellH = cam.scaleY;
    const fillCache = new Map<string, string>();
    const fillOf = (ch: string): string => {
      let cached = fillCache.get(ch);
      if (cached === undefined) {
        cached = resolveGridTileFill(ch, item.palette, props.theme);
        fillCache.set(ch, cached);
      }
      return cached;
    };

    if (cellW < 2 || cellH < 2) {
      const colStride = Math.max(1, Math.ceil(2 / Math.max(1e-9, cellW)));
      const rowStride = Math.max(1, Math.ceil(2 / Math.max(1e-9, cellH)));
      const bgFill = fillOf('.');

      // Paint visible grid extent once with background fill
      const visX = gridColToX(minCol);
      const visY = gridRowSpanToY(minRow, maxRow - minRow + 1);
      ctx.fillStyle = bgFill;
      ctx.fillRect(visX, visY, (maxCol - minCol + 1) * cellW, (maxRow - minRow + 1) * cellH);

      const sampleBlockChar = (r0: number, spanR: number, c0: number, spanC: number): string => {
        const rMid = r0 + (spanR >> 1);
        const cMid = c0 + (spanC >> 1);
        const midCh = item.rows[rMid]?.[cMid] ?? ' ';
        if (midCh !== '.' && midCh !== ' ') return midCh;
        const rEnd = r0 + spanR - 1;
        const cEnd = c0 + spanC - 1;
        const rowTop = item.rows[r0] ?? '';
        const chTL = rowTop[c0] ?? ' ';
        if (chTL !== '.' && chTL !== ' ') return chTL;
        const chTR = rowTop[cEnd] ?? ' ';
        if (chTR !== '.' && chTR !== ' ') return chTR;
        const rowBot = item.rows[rEnd] ?? '';
        const chBL = rowBot[c0] ?? ' ';
        if (chBL !== '.' && chBL !== ' ') return chBL;
        const chBR = rowBot[cEnd] ?? ' ';
        if (chBR !== '.' && chBR !== ' ') return chBR;
        return midCh;
      };

      for (let r = minRow; r <= maxRow; r += rowStride) {
        const spanR = Math.min(rowStride, maxRow - r + 1);
        const ry = gridRowSpanToY(r, spanR);
        const rh = spanR * cellH;

        let runFill: string | null = null;
        let runStartCol = minCol;
        let runCols = 0;

        for (let c = minCol; c <= maxCol; c += colStride) {
          const spanC = Math.min(colStride, maxCol - c + 1);
          const ch = sampleBlockChar(r, spanR, c, spanC);
          const fill = fillOf(ch);
          if (fill === bgFill) {
            if (runFill !== null) {
              ctx.fillStyle = runFill;
              ctx.fillRect(gridColToX(runStartCol), ry, runCols * cellW, rh);
              runFill = null;
              runCols = 0;
            }
            continue;
          }
          if (fill === runFill) {
            runCols += spanC;
          } else {
            if (runFill !== null) {
              ctx.fillStyle = runFill;
              ctx.fillRect(gridColToX(runStartCol), ry, runCols * cellW, rh);
            }
            runFill = fill;
            runStartCol = c;
            runCols = spanC;
          }
        }
        if (runFill !== null) {
          ctx.fillStyle = runFill;
          ctx.fillRect(gridColToX(runStartCol), ry, runCols * cellW, rh);
        }
      }

      // Subtle outer boundary around the full grid extent
      ctx.strokeStyle = surface.gridBorder;
      ctx.lineWidth = 1;
      ctx.strokeRect(gridColToX(0), gridRowSpanToY(0, item.h), item.w * cellW, item.h * cellH);
      continue;
    }

    const drawBorders = Math.min(cellW, cellH) >= 10;
    const drawChars = item.chars !== false && Math.min(cellW, cellH) >= 15;
    const charFontPx = Math.max(12, Math.min(20, Math.floor(Math.min(cellW, cellH) * 0.6)));

    if (!drawBorders && !drawChars) {
      for (let r = minRow; r <= maxRow; r += 1) {
        const rowStr = item.rows[r] ?? '';
        const ry = gridRowSpanToY(r, 1);
        let runFill: string | null = null;
        let runStartCol = minCol;
        let runCols = 0;
        for (let c = minCol; c <= maxCol; c += 1) {
          const fill = fillOf(rowStr[c] ?? ' ');
          if (fill === runFill) {
            runCols += 1;
          } else {
            if (runFill !== null) {
              ctx.fillStyle = runFill;
              ctx.fillRect(gridColToX(runStartCol), ry, runCols * cellW, cellH);
            }
            runFill = fill;
            runStartCol = c;
            runCols = 1;
          }
        }
        if (runFill !== null) {
          ctx.fillStyle = runFill;
          ctx.fillRect(gridColToX(runStartCol), ry, runCols * cellW, cellH);
        }
      }
      continue;
    }

    if (drawChars) {
      ctx.font = `600 ${charFontPx}px "JetBrains Mono", ui-monospace, monospace`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
    }

    for (let r = minRow; r <= maxRow; r += 1) {
      const rowStr = item.rows[r] ?? '';
      const ry = gridRowSpanToY(r, 1);
      for (let c = minCol; c <= maxCol; c += 1) {
        const ch = rowStr[c] ?? ' ';
        const rx = gridColToX(c);

        ctx.fillStyle = fillOf(ch);
        ctx.fillRect(rx, ry, cellW, cellH);

        if (drawBorders) {
          ctx.strokeStyle = surface.gridCellBorder;
          ctx.lineWidth = 1;
          ctx.strokeRect(rx, ry, cellW, cellH);
        }

        if (drawChars && ch !== ' ') {
          ctx.fillStyle = surface.gridCharText;
          ctx.fillText(ch, rx + cellW * 0.5, ry + cellH * 0.5);
        }
      }
    }
  }

  // Pass 2: Polygons, Rectangles, and Cell Highlights
  items.forEach((item, idx) => {
    const col = resolveItemColor(item.color, item.group, idx);
    if (item.op === 'rect') {
      const [sx0, sy0] = worldToScreen(cam, vp, item.min[0], item.min[1]);
      const [sx1, sy1] = worldToScreen(cam, vp, item.max[0], item.max[1]);
      const rx = Math.min(sx0, sx1);
      const ry = Math.min(sy0, sy1);
      const rw = Math.abs(sx1 - sx0);
      const rh = Math.abs(sy1 - sy0);

      ctx.save();
      if (item.fill !== false) {
        ctx.fillStyle = col.fillSoft;
        ctx.fillRect(rx, ry, rw, rh);
      }
      if (item.dashed) ctx.setLineDash([6, 4]);
      ctx.strokeStyle = col.stroke;
      ctx.lineWidth = 1.75;
      ctx.strokeRect(rx, ry, rw, rh);
      ctx.restore();
    } else if (item.op === 'poly' && item.coords.length >= 4) {
      ctx.save();
      ctx.beginPath();
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        const [sx, sy] = worldToScreen(cam, vp, item.coords[i]!, item.coords[i + 1]!);
        if (i === 0) ctx.moveTo(sx, sy);
        else ctx.lineTo(sx, sy);
      }
      if (item.closed) ctx.closePath();
      if (item.fill !== false && item.closed) {
        ctx.fillStyle = col.fillSoft;
        ctx.fill();
      }
      if (item.dashed) ctx.setLineDash([6, 4]);
      ctx.strokeStyle = col.stroke;
      ctx.lineWidth = 1.8;
      ctx.stroke();
      ctx.restore();
    } else if (item.op === 'cells') {
      const isBornNow = hasSteps && !item.bg && item.bornStep === props.currentStep;
      const rawW = cam.scaleX;
      const rawH = cam.scaleY;
      const drawW = Math.max(1.5, rawW);
      const drawH = Math.max(1.5, rawH);
      const drawCellBorder = Math.min(rawW, rawH) >= 4;
      ctx.save();
      ctx.fillStyle = col.fillSoft;
      ctx.strokeStyle = col.stroke;
      ctx.lineWidth = isBornNow ? 2.2 : 1.4;
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        const rx = gridColToX(item.coords[i]!);
        const ry = gridRowSpanToY(item.coords[i + 1]!, 1);
        if (rx + drawW < vp.plotLeft || rx > plotRight || ry + drawH < vp.plotTop || ry > plotBottom) {
          continue;
        }
        ctx.fillRect(rx, ry, drawW, drawH);
        if (drawCellBorder) {
          ctx.strokeRect(rx, ry, rawW, rawH);
        }
      }
      ctx.restore();
    }
  });

  // Pass 3: Point Clouds (`op: 'points'`) — batched for 50k+ points at 60 FPS
  items.forEach((item, idx) => {
    if (item.op !== 'points') return;
    const col = resolveItemColor(item.color, item.group, idx);
    const totalPts = Math.floor(item.coords.length / 2);
    const radius = item.size ?? (item.bg ? 2.6 : totalPts > 2000 ? 3.2 : 4.2);
    const isBornNow = hasSteps && !item.bg && item.bornStep === props.currentStep;

    ctx.save();
    if (isBornNow && totalPts <= 4000) {
      ctx.fillStyle = col.halo;
      let batchCount = 0;
      ctx.beginPath();
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        const [sx, sy] = worldToScreen(cam, vp, item.coords[i]!, item.coords[i + 1]!);
        if (
          sx < vp.plotLeft - 10 ||
          sx > plotRight + 10 ||
          sy < vp.plotTop - 10 ||
          sy > plotBottom + 10
        ) {
          continue;
        }
        ctx.moveTo(sx + radius + 4.5, sy);
        ctx.arc(sx, sy, radius + 4.5, 0, Math.PI * 2);
        batchCount += 1;
        if (batchCount >= 512) {
          ctx.fill();
          ctx.beginPath();
          batchCount = 0;
        }
      }
      if (batchCount > 0) ctx.fill();
    }

    ctx.fillStyle = item.bg && !item.color ? surface.bgPointFill : col.stroke;
    if (totalPts > 12000 || radius <= 1.8) {
      const d = Math.max(2, radius * 1.85);
      const half = d * 0.5;
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        const [sx, sy] = worldToScreen(cam, vp, item.coords[i]!, item.coords[i + 1]!);
        if (
          sx < vp.plotLeft - half ||
          sx > plotRight + half ||
          sy < vp.plotTop - half ||
          sy > plotBottom + half
        ) {
          continue;
        }
        ctx.fillRect(sx - half, sy - half, d, d);
      }
    } else {
      let batchCount = 0;
      ctx.beginPath();
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        const [sx, sy] = worldToScreen(cam, vp, item.coords[i]!, item.coords[i + 1]!);
        if (
          sx < vp.plotLeft - radius ||
          sx > plotRight + radius ||
          sy < vp.plotTop - radius ||
          sy > plotBottom + radius
        ) {
          continue;
        }
        ctx.moveTo(sx + radius, sy);
        ctx.arc(sx, sy, radius, 0, Math.PI * 2);
        batchCount += 1;
        if (batchCount >= 768) {
          ctx.fill();
          ctx.beginPath();
          batchCount = 0;
        }
      }
      if (batchCount > 0) ctx.fill();
    }
    ctx.restore();
  });

  // Pass 4: Axis projections (`point.axes === true`)
  items.forEach((item, idx) => {
    if (item.op !== 'point' || !item.axes) return;
    const col = resolveItemColor(item.color, item.group, idx);
    const [sx, sy] = worldToScreen(cam, vp, item.x, item.y);
    ctx.save();
    ctx.strokeStyle = col.stroke;
    ctx.globalAlpha = 0.72;
    ctx.lineWidth = 1.4;
    ctx.setLineDash([5, 5]);
    ctx.beginPath();
    ctx.moveTo(vp.plotLeft, sy);
    ctx.lineTo(sx, sy);
    ctx.moveTo(sx, sy);
    ctx.lineTo(sx, plotBottom);
    ctx.stroke();
    ctx.restore();
  });

  // Pass 5: Paths, Segments, Midpoints, Measures, Arrows, and Graph Edges
  items.forEach((item, idx) => {
    const col = resolveItemColor(item.color, item.group, idx);

    if (item.op === 'path' && item.coords.length >= 4) {
      ctx.save();
      if (item.dashed) ctx.setLineDash([6, 4]);
      ctx.strokeStyle = col.stroke;
      ctx.lineWidth = 2.4;
      ctx.lineJoin = 'round';
      ctx.lineCap = 'round';
      ctx.beginPath();
      const screenPts: Array<[number, number]> = [];
      for (let i = 0; i + 1 < item.coords.length; i += 2) {
        const pt = worldToScreen(
          cam,
          vp,
          item.coords[i]! + cellCenterOffset,
          item.coords[i + 1]! + cellCenterOffset,
        );
        screenPts.push(pt);
        if (i === 0) ctx.moveTo(pt[0], pt[1]);
        else ctx.lineTo(pt[0], pt[1]);
      }
      ctx.stroke();
      ctx.setLineDash([]);
      if (item.arrows) {
        const stepStride = Math.max(1, Math.floor(screenPts.length / 18));
        for (let i = stepStride; i < screenPts.length; i += stepStride) {
          const prev = screenPts[i - 1]!;
          const cur = screenPts[i]!;
          if (Math.hypot(cur[0] - prev[0], cur[1] - prev[1]) >= 14) {
            drawArrowhead(
              ctx,
              cur[0],
              cur[1],
              Math.atan2(cur[1] - prev[1], cur[0] - prev[0]),
              col.stroke,
              8,
            );
          }
        }
      }
      ctx.restore();
    } else if (item.op === 'segment') {
      const [ax, ay] = worldToScreen(cam, vp, item.a[0], item.a[1]);
      const [bx, by] = worldToScreen(cam, vp, item.b[0], item.b[1]);
      ctx.save();
      if (item.dashed) ctx.setLineDash([6, 5]);
      ctx.strokeStyle = col.stroke;
      ctx.lineWidth = item.width ?? 2;
      ctx.beginPath();
      ctx.moveTo(ax, ay);
      ctx.lineTo(bx, by);
      ctx.stroke();
      ctx.restore();
    } else if (item.op === 'midpoint') {
      const [ax, ay] = worldToScreen(cam, vp, item.a[0], item.a[1]);
      const [mx, my] = worldToScreen(cam, vp, item.mid[0], item.mid[1]);
      const [bx, by] = worldToScreen(cam, vp, item.b[0], item.b[1]);
      ctx.save();
      ctx.setLineDash([7, 5]);
      ctx.strokeStyle = col.stroke;
      ctx.lineWidth = 2.1;
      ctx.beginPath();
      ctx.moveTo(ax, ay);
      ctx.lineTo(mx, my);
      ctx.lineTo(bx, by);
      ctx.stroke();
      ctx.setLineDash([]);
      ctx.fillStyle = col.stroke;
      ctx.beginPath();
      ctx.arc(mx, my, 4.6, 0, Math.PI * 2);
      ctx.fill();
      ctx.restore();
    } else if (item.op === 'measure') {
      const [ax, ay] = worldToScreen(cam, vp, item.a[0], item.a[1]);
      const [bx, by] = worldToScreen(cam, vp, item.b[0], item.b[1]);
      const rulerStroke = item.color
        ? col.stroke
        : props.theme === 'dark'
          ? 'rgba(226, 232, 240, 0.72)'
          : 'rgba(51, 65, 85, 0.72)';
      ctx.save();
      ctx.strokeStyle = rulerStroke;
      ctx.lineWidth = 1.6;
      ctx.setLineDash([6, 5]);
      ctx.beginPath();
      ctx.moveTo(ax, ay);
      ctx.lineTo(bx, by);
      ctx.stroke();

      // End tick caps
      ctx.setLineDash([]);
      const angle = Math.atan2(by - ay, bx - ax) + Math.PI * 0.5;
      const cap = 5;
      const cxOff = Math.cos(angle) * cap;
      const cyOff = Math.sin(angle) * cap;
      ctx.beginPath();
      ctx.moveTo(ax - cxOff, ay - cyOff);
      ctx.lineTo(ax + cxOff, ay + cyOff);
      ctx.moveTo(bx - cxOff, by - cyOff);
      ctx.lineTo(bx + cxOff, by + cyOff);
      ctx.stroke();
      ctx.restore();
    } else if (item.op === 'arrow') {
      const [fx, fy] = worldToScreen(cam, vp, item.from[0], item.from[1]);
      const [tx, ty] = worldToScreen(cam, vp, item.to[0], item.to[1]);
      const hitsTarget = targetCoords.some(([px, py]) => Math.hypot(px - tx, py - ty) < 4);
      const pullback = hitsTarget ? 12 : 5.5;

      ctx.save();
      ctx.strokeStyle = col.stroke;
      ctx.lineWidth = 2.1;
      if (item.dashed) ctx.setLineDash([6, 5]);

      if (item.curve && Math.abs(item.curve) > 1e-4) {
        const ctrlWorld = computeArrowControlPoint(item.from, item.to, item.curve);
        const [cx, cy] = worldToScreen(cam, vp, ctrlWorld[0], ctrlWorld[1]);
        const tanX = tx - cx;
        const tanY = ty - cy;
        const tanLen = Math.max(1e-6, Math.hypot(tanX, tanY));
        const endX = tanLen > pullback * 1.5 ? tx - (tanX / tanLen) * pullback : tx;
        const endY = tanLen > pullback * 1.5 ? ty - (tanY / tanLen) * pullback : ty;

        ctx.beginPath();
        ctx.moveTo(fx, fy);
        ctx.quadraticCurveTo(cx, cy, endX, endY);
        ctx.stroke();
        ctx.setLineDash([]);
        drawArrowhead(ctx, endX, endY, Math.atan2(tanY, tanX), col.stroke, 10.5);
      } else {
        const dx = tx - fx;
        const dy = ty - fy;
        const len = Math.max(1e-6, Math.hypot(dx, dy));
        const endX = len > pullback * 1.5 ? tx - (dx / len) * pullback : tx;
        const endY = len > pullback * 1.5 ? ty - (dy / len) * pullback : ty;

        ctx.beginPath();
        ctx.moveTo(fx, fy);
        ctx.lineTo(endX, endY);
        ctx.stroke();
        ctx.setLineDash([]);
        drawArrowhead(ctx, endX, endY, Math.atan2(dy, dx), col.stroke, 10.5);
      }
      ctx.restore();
    }
  });

  // Graph Edges & Nodes
  if (gLayout) {
    const isLargeGraph = gLayout.nodes.length > 2000 || gLayout.edges.length > 5000;
    if (isLargeGraph) {
      // Batched fast path for huge graphs (prevents main-thread stall on 100k nodes/edges)
      const defaultCol = resolveItemColor(undefined, undefined, 0);
      ctx.save();
      ctx.strokeStyle = defaultCol.stroke;
      ctx.globalAlpha = 0.45;
      ctx.lineWidth = 1;
      const edgeStride = gLayout.edges.length > 25000 ? Math.ceil(gLayout.edges.length / 25000) : 1;
      let segCount = 0;
      ctx.beginPath();
      for (let i = 0; i < gLayout.edges.length; i += edgeStride) {
        const ed = gLayout.edges[i]!;
        const pu = gLayout.positions.get(ed.u);
        const pv = gLayout.positions.get(ed.v);
        if (!pu || !pv) continue;
        const fx = plotCenterX + (pu[0] - cam.centerX) * cam.scaleX;
        const fy = yUp
          ? plotCenterY - (pu[1] - cam.centerY) * cam.scaleY
          : plotCenterY + (pu[1] - cam.centerY) * cam.scaleY;
        const tx = plotCenterX + (pv[0] - cam.centerX) * cam.scaleX;
        const ty = yUp
          ? plotCenterY - (pv[1] - cam.centerY) * cam.scaleY
          : plotCenterY + (pv[1] - cam.centerY) * cam.scaleY;
        if (
          (fx < vp.plotLeft && tx < vp.plotLeft) ||
          (fx > plotRight && tx > plotRight) ||
          (fy < vp.plotTop && ty < vp.plotTop) ||
          (fy > plotBottom && ty > plotBottom)
        ) {
          continue;
        }
        ctx.moveTo(fx, fy);
        ctx.lineTo(tx, ty);
        segCount += 1;
        if (segCount >= 4096) {
          ctx.stroke();
          ctx.beginPath();
          segCount = 0;
        }
      }
      if (segCount > 0) ctx.stroke();
      ctx.restore();

      ctx.save();
      ctx.fillStyle = defaultCol.stroke;
      const nodeStride = gLayout.nodes.length > 25000 ? Math.ceil(gLayout.nodes.length / 25000) : 1;
      for (let i = 0; i < gLayout.nodes.length; i += nodeStride) {
        const nd = gLayout.nodes[i]!;
        const sx = plotCenterX + (nd.x - cam.centerX) * cam.scaleX;
        const sy = yUp
          ? plotCenterY - (nd.y - cam.centerY) * cam.scaleY
          : plotCenterY + (nd.y - cam.centerY) * cam.scaleY;
        if (sx < vp.plotLeft - 4 || sx > plotRight + 4 || sy < vp.plotTop - 4 || sy > plotBottom + 4) {
          continue;
        }
        if (nd.color || nd.group || nd.target) {
          const col = resolveItemColor(nd.color, nd.group, i);
          ctx.fillStyle = col.stroke;
          const sz = nd.target ? 8 : 4;
          ctx.fillRect(sx - sz * 0.5, sy - sz * 0.5, sz, sz);
          ctx.fillStyle = defaultCol.stroke;
        } else {
          ctx.fillRect(sx - 2, sy - 2, 4, 4);
        }
      }
      ctx.restore();
    } else {
      const NODE_R = 14;
      gLayout.edges.forEach((ed, idx) => {
        const pu = gLayout.positions.get(ed.u);
        const pv = gLayout.positions.get(ed.v);
        if (!pu || !pv) return;
        const [fx, fy] = worldToScreen(cam, vp, pu[0], pu[1]);
        const [tx, ty] = worldToScreen(cam, vp, pv[0], pv[1]);
        const col = resolveItemColor(ed.color, ed.group, idx);

        ctx.save();
        ctx.strokeStyle = col.stroke;
        ctx.lineWidth = 1.9;
        if (ed.dashed) ctx.setLineDash([6, 4]);

        if (Math.abs(ed.curve) > 1e-4) {
          const ctrlW = computeArrowControlPoint(pu, pv, ed.curve);
          const [cx, cy] = worldToScreen(cam, vp, ctrlW[0], ctrlW[1]);
          const tanX = tx - cx;
          const tanY = ty - cy;
          const tanLen = Math.max(1e-6, Math.hypot(tanX, tanY));
          const pullback = ed.directed ? NODE_R + 2 : NODE_R;
          const endX = tanLen > pullback * 1.5 ? tx - (tanX / tanLen) * pullback : tx;
          const endY = tanLen > pullback * 1.5 ? ty - (tanY / tanLen) * pullback : ty;
          ctx.beginPath();
          ctx.moveTo(fx, fy);
          ctx.quadraticCurveTo(cx, cy, endX, endY);
          ctx.stroke();
          ctx.setLineDash([]);
          if (ed.directed) {
            drawArrowhead(ctx, endX, endY, Math.atan2(tanY, tanX), col.stroke, 9.5);
          }
        } else {
          const dx = tx - fx;
          const dy = ty - fy;
          const len = Math.max(1e-6, Math.hypot(dx, dy));
          const pullback = ed.directed ? NODE_R + 2 : 0;
          const endX = len > pullback * 1.5 ? tx - (dx / len) * pullback : tx;
          const endY = len > pullback * 1.5 ? ty - (dy / len) * pullback : ty;
          ctx.beginPath();
          ctx.moveTo(fx, fy);
          ctx.lineTo(endX, endY);
          ctx.stroke();
          ctx.setLineDash([]);
          if (ed.directed) {
            drawArrowhead(ctx, endX, endY, Math.atan2(dy, dx), col.stroke, 9.5);
          }
        }
        ctx.restore();
      });

      gLayout.nodes.forEach((nd, idx) => {
        const [sx, sy] = worldToScreen(cam, vp, nd.x, nd.y);
        const col = resolveItemColor(nd.color, nd.group, idx);
        const isBornNow = hasSteps && nd.bornStep === props.currentStep;

        ctx.save();
        if (isBornNow || nd.target) {
          ctx.fillStyle = col.halo;
          ctx.beginPath();
          ctx.arc(sx, sy, NODE_R + 6, 0, Math.PI * 2);
          ctx.fill();
        }
        ctx.fillStyle = surface.plotBg;
        ctx.beginPath();
        ctx.arc(sx, sy, NODE_R, 0, Math.PI * 2);
        ctx.fill();

        ctx.fillStyle = col.fillSoft;
        ctx.strokeStyle = col.stroke;
        ctx.lineWidth = nd.target ? 2.6 : 1.9;
        ctx.beginPath();
        ctx.arc(sx, sy, NODE_R, 0, Math.PI * 2);
        ctx.fill();
        ctx.stroke();

        if (nd.label.length <= 3) {
          ctx.font = '700 12px "JetBrains Mono", ui-monospace, monospace';
          ctx.fillStyle = surface.gridCharText;
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          ctx.fillText(nd.label, sx, sy + 0.5);
        }
        ctx.restore();
      });
    }
  }

  // Pass 6: Foreground & Named Points (`op: 'point'`)
  items.forEach((item, idx) => {
    if (item.op !== 'point') return;
    const col = resolveItemColor(item.color, item.group, idx);
    const [sx, sy] = worldToScreen(cam, vp, item.x, item.y);
    const isBornNow = hasSteps && !item.bg && item.bornStep === props.currentStep;
    const baseR = item.size ?? (item.bg ? 2.8 : 4.8);

    ctx.save();
    if (isBornNow) {
      ctx.fillStyle = col.halo;
      ctx.beginPath();
      ctx.arc(sx, sy, (item.target ? 14 : baseR) + 6, 0, Math.PI * 2);
      ctx.fill();
    }

    if (item.target) {
      // Signature double bullseye target ring (matching X in Screenshots 1–3)
      ctx.fillStyle = col.fillSoft;
      ctx.beginPath();
      ctx.arc(sx, sy, 13.5, 0, Math.PI * 2);
      ctx.fill();

      ctx.strokeStyle = col.stroke;
      ctx.lineWidth = 2.1;
      ctx.beginPath();
      ctx.arc(sx, sy, 10.5, 0, Math.PI * 2);
      ctx.stroke();

      ctx.fillStyle = col.stroke;
      ctx.beginPath();
      ctx.arc(sx, sy, 4.1, 0, Math.PI * 2);
      ctx.fill();
    } else {
      ctx.fillStyle = item.bg && !item.color ? surface.bgPointFill : col.stroke;
      ctx.beginPath();
      ctx.arc(sx, sy, baseR, 0, Math.PI * 2);
      ctx.fill();

      if (!item.bg) {
        ctx.strokeStyle = surface.plotBg;
        ctx.lineWidth = 1.2;
        ctx.stroke();
      }
    }
    ctx.restore();
  });

  // Restore plot clip, draw crisp plot border and 12px JetBrains Mono axis ticks
  ctx.restore();

  ctx.strokeStyle = surface.gridBorder;
  ctx.lineWidth = 1;
  ctx.strokeRect(
    Math.round(vp.plotLeft) + 0.5,
    Math.round(vp.plotTop) + 0.5,
    Math.round(vp.plotWidth),
    Math.round(vp.plotHeight),
  );

  if (xTicks && yTicks && props.scene.kind !== 'graph') {
    ctx.font = CANVAS_MONO_FONT;
    ctx.fillStyle = surface.tickText;

    ctx.textAlign = 'center';
    ctx.textBaseline = 'top';
    for (const gx of xTicks.gridValues) {
      if (!xTicks.labelValues.has(gx)) continue;
      const [sx] = worldToScreen(cam, vp, gx, 0);
      if (sx < vp.plotLeft + 16 || sx > plotRight - 16) continue;
      ctx.fillText(formatTickNumber(gx, xTicks.gridStep), sx, plotBottom + 9);
    }

    ctx.textAlign = 'right';
    ctx.textBaseline = 'middle';
    for (const gy of yTicks.gridValues) {
      if (!yTicks.labelValues.has(gy)) continue;
      const [, sy] = worldToScreen(cam, vp, 0, gy);
      if (sy < vp.plotTop + 8 || sy > plotBottom - 8) continue;
      ctx.fillText(formatTickNumber(gy, yTicks.gridStep), vp.plotLeft - 9, sy);
    }
  }

  ctx.restore();
}

function zoomIn(): void {
  if (!cameraState) cameraState = computeAutoCamera();
  cancelCameraAnimation();
  userOverrodeCamera.value = true;
  const vp = viewport.value;
  cameraState = zoomCameraAtScreenPoint(
    cameraState,
    vp,
    vp.plotLeft + vp.plotWidth * 0.5,
    vp.plotTop + vp.plotHeight * 0.5,
    1.35,
  );
  scheduleRender();
}

function zoomOut(): void {
  if (!cameraState) cameraState = computeAutoCamera();
  cancelCameraAnimation();
  userOverrodeCamera.value = true;
  const vp = viewport.value;
  cameraState = zoomCameraAtScreenPoint(
    cameraState,
    vp,
    vp.plotLeft + vp.plotWidth * 0.5,
    vp.plotTop + vp.plotHeight * 0.5,
    1 / 1.35,
  );
  scheduleRender();
}

function resetView(): void {
  userOverrodeCamera.value = false;
  transitionToCamera(computeAutoCamera(), true);
}

function onPointerDown(event: PointerEvent): void {
  if (event.pointerType === 'mouse' && event.button !== 0) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest('.vis-hud-controls')) return;

  cancelCameraAnimation();
  isPanning.value = true;
  panPointerId = event.pointerId;
  lastPanX = event.clientX;
  lastPanY = event.clientY;
  hoverHit.value = null;
  try {
    (event.currentTarget as HTMLElement | null)?.setPointerCapture?.(event.pointerId);
  } catch {
    // Ignore synthetic events
  }
}

function onPointerMove(event: PointerEvent): void {
  const el = hostRef.value;
  if (!el) return;

  if (isPanning.value && panPointerId === event.pointerId) {
    if (!cameraState) cameraState = computeAutoCamera();
    const dx = event.clientX - lastPanX;
    const dy = event.clientY - lastPanY;
    lastPanX = event.clientX;
    lastPanY = event.clientY;
    if (Math.abs(dx) > 0 || Math.abs(dy) > 0) {
      userOverrodeCamera.value = true;
      cameraState = panCameraByPixels(cameraState, dx, dy);
      scheduleRender();
    }
    return;
  }

  // Hover hit testing
  if (!cameraState) return;
  const rect = el.getBoundingClientRect();
  const sx = event.clientX - rect.left;
  const sy = event.clientY - rect.top;
  const vp = viewport.value;

  let best: SpatialHoverTarget | null = null;
  let bestDist = Number.POSITIVE_INFINITY;
  for (const t of hoverTargets) {
    const d = Math.hypot(t.sx - sx, t.sy - sy);
    if (d <= t.radius && d < bestDist) {
      bestDist = d;
      best = t;
    }
  }

  if (best) {
    hoverHit.value = {
      screenX: best.sx,
      screenY: best.sy,
      worldX: best.wx,
      worldY: best.wy,
      label: best.label,
      group: best.group,
      bornStep: best.bornStep,
      extra: best.extra,
    };
    return;
  }

  // Grid cell hover fallback
  if (hasGridBase.value) {
    const [wx, wy] = screenToWorld(cameraState, vp, sx, sy);
    const col = Math.floor(wx);
    const row = Math.floor(wy);
    for (let i = visibleItems.value.length - 1; i >= 0; i -= 1) {
      const it = visibleItems.value[i]!;
      if (it.op === 'grid' && col >= 0 && col < it.w && row >= 0 && row < it.h) {
        const ch = it.rows[row]?.[col] ?? ' ';
        hoverHit.value = {
          screenX: sx,
          screenY: sy,
          worldX: col,
          worldY: row,
          label: `Клетка (${formatVisNumber(col)}, ${formatVisNumber(row)})`,
          extra: `Символ: '${ch}'`,
          group: it.group,
          bornStep: it.bornStep,
        };
        return;
      }
    }
  }

  hoverHit.value = null;
}

function stopPanning(event: PointerEvent): void {
  if (!isPanning.value) return;
  isPanning.value = false;
  try {
    if (panPointerId !== null) {
      (event.currentTarget as HTMLElement | null)?.releasePointerCapture?.(panPointerId);
    }
  } catch {
    // Ignore
  }
  panPointerId = null;
}

function onWheel(event: WheelEvent): void {
  const el = hostRef.value;
  if (!el) return;
  event.preventDefault();
  if (!cameraState) cameraState = computeAutoCamera();
  cancelCameraAnimation();
  userOverrodeCamera.value = true;

  const rect = el.getBoundingClientRect();
  const sx = event.clientX - rect.left;
  const sy = event.clientY - rect.top;
  const factor = Math.exp(-event.deltaY * 0.0016);
  cameraState = zoomCameraAtScreenPoint(
    cameraState,
    viewport.value,
    sx,
    sy,
    Math.max(0.4, Math.min(2.5, factor)),
  );
  scheduleRender();
}

function syncHostSize(): void {
  const el = hostRef.value;
  if (!el) return;
  const rect = el.getBoundingClientRect();
  if (rect.width > 40 && rect.height > 40) {
    const nextW = Math.round(rect.width);
    const nextH = Math.round(rect.height);
    if (nextW !== hostWidth.value || nextH !== hostHeight.value) {
      cancelCameraAnimation();
      hostWidth.value = nextW;
      hostHeight.value = nextH;
      if (!userOverrodeCamera.value) {
        cameraState = computeAutoCamera();
      }
      renderFrame();
    }
  }
}

watch(
  () => props.scene,
  (nextScene, prevScene) => {
    hoverHit.value = null;
    if (
      !prevScene ||
      nextScene.id !== prevScene.id ||
      nextScene.name !== prevScene.name ||
      nextScene.kind !== prevScene.kind ||
      nextScene.yAxis !== prevScene.yAxis ||
      nextScene.scale !== prevScene.scale
    ) {
      userOverrodeCamera.value = false;
      transitionToCamera(computeAutoCamera(), false);
    } else if (!userOverrodeCamera.value) {
      transitionToCamera(computeAutoCamera(), true);
    } else {
      cancelCameraAnimation();
      scheduleRender();
    }
  },
);

watch(
  () => props.currentStep,
  () => {
    hoverHit.value = null;
    if (!userOverrodeCamera.value || currentStepFocus.value !== undefined) {
      transitionToCamera(computeAutoCamera(), true);
    } else {
      scheduleRender();
    }
  },
);

watch(
  [() => props.theme, () => props.hiddenGroups],
  () => {
    if (!userOverrodeCamera.value) {
      transitionToCamera(computeAutoCamera(), false);
    } else {
      scheduleRender();
    }
  },
  { deep: false },
);

onMounted(async () => {
  await nextTick();
  syncHostSize();
  cameraState = computeAutoCamera();
  renderFrame();
  if (typeof ResizeObserver !== 'undefined' && hostRef.value) {
    resizeObserver = new ResizeObserver(() => syncHostSize());
    resizeObserver.observe(hostRef.value);
  }
});

onBeforeUnmount(() => {
  cancelCameraAnimation();
  if (drawRafId !== null && typeof cancelAnimationFrame === 'function') {
    cancelAnimationFrame(drawRafId);
  }
  resizeObserver?.disconnect();
  resizeObserver = null;
});

function badgeStyle(badge: PlacedBadge): Record<string, string> {
  const base: Record<string, string> = {
    transform: `translate3d(${badge.left}px, ${badge.top}px, 0)`,
  };
  if (
    badge.variant === 'target' ||
    badge.variant === 'axis-x' ||
    badge.variant === 'axis-y'
  ) {
    base.backgroundColor = badge.solidBg;
    base.borderColor = badge.solidBg;
    base.color = badge.solidFg;
  } else if (badge.variant === 'callout' || badge.variant === 'measure') {
    base.borderColor = badge.strokeColor;
  }
  return base;
}

const tooltipPositionStyle = computed(() => {
  const h = hoverHit.value;
  if (!h) return {};
  const left = Math.min(Math.max(10, h.screenX + 14), Math.max(18, hostWidth.value - 230));
  const top = Math.max(8, h.screenY - 56);
  return {
    transform: `translate3d(${Math.round(left)}px, ${Math.round(top)}px, 0)`,
  };
});

defineExpose({
  zoomIn,
  zoomOut,
  resetView,
});
</script>

<template>
  <div
    ref="host"
    class="vis-canvas-host"
    :class="[`theme-${theme}`, { 'is-panning': isPanning }]"
    data-testid="vis-canvas-2d"
    @pointerdown="onPointerDown"
    @pointermove="onPointerMove"
    @pointerup="stopPanning"
    @pointercancel="stopPanning"
    @pointerleave="hoverHit = null"
    @wheel="onWheel"
  >
    <canvas
      ref="canvas"
      class="vis-canvas-layer"
      data-testid="vis-canvas-element"
    />

    <!-- Layer 2: Collision-Avoided DOM Badges (<= 64 pills) -->
    <div class="vis-badge-layer" aria-hidden="false" data-testid="vis-badge-layer">
      <div
        v-for="badge in placedBadges"
        :key="badge.id"
        class="vis-badge"
        :class="`variant-${badge.variant}`"
        :style="badgeStyle(badge)"
        :data-testid="`vis-badge-${badge.variant}`"
      >
        {{ badge.text }}
      </div>
    </div>

    <!-- Floating Zoom / Reset Controls -->
    <div class="vis-hud-controls" data-testid="vis-hud-controls">
      <button
        type="button"
        class="hud-btn hud-btn-icon"
        data-testid="vis-zoom-in"
        aria-label="Приблизить (+)"
        title="Приблизить (+)"
        @click.stop="zoomIn"
      >
        +
      </button>
      <button
        type="button"
        class="hud-btn hud-btn-icon"
        data-testid="vis-zoom-out"
        aria-label="Отдалить (−)"
        title="Отдалить (−)"
        @click.stop="zoomOut"
      >
        −
      </button>
      <button
        type="button"
        class="hud-btn"
        data-testid="vis-zoom-reset"
        title="Сбросить масштаб и центрирование (0)"
        @click.stop="resetView"
      >
        Сброс
      </button>
    </div>

    <!-- Hover Inspection Tooltip -->
    <div
      v-if="hoverHit"
      class="vis-hover-tooltip"
      :style="tooltipPositionStyle"
      data-testid="vis-hover-tooltip"
    >
      <div v-if="hoverHit.label" class="tt-label">{{ hoverHit.label }}</div>
      <div class="tt-coords">{{ formatPointCoords(hoverHit.worldX, hoverHit.worldY, 4) }}</div>
      <div v-if="hoverHit.extra" class="tt-meta">{{ hoverHit.extra }}</div>
      <div v-if="hoverHit.group || hoverHit.bornStep > 0" class="tt-meta">
        <template v-if="hoverHit.group">{{ hoverHit.group }}</template>
        <template v-if="hoverHit.group && hoverHit.bornStep > 0"> · </template>
        <template v-if="hoverHit.bornStep > 0">Шаг {{ hoverHit.bornStep }}</template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.vis-canvas-host {
  position: relative;
  flex: 1;
  min-height: 180px;
  width: 100%;
  overflow: hidden;
  cursor: grab;
  user-select: none;
  touch-action: none;
}

.vis-canvas-host.is-panning {
  cursor: grabbing;
}

.vis-canvas-layer {
  display: block;
  width: 100%;
  height: 100%;
}

.vis-badge-layer {
  position: absolute;
  inset: 0;
  pointer-events: none;
  overflow: hidden;
}

.vis-badge {
  position: absolute;
  left: 0;
  top: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0.12rem 0.45rem;
  border-radius: 5px;
  border: 1.25px solid transparent;
  font-family: var(--font-mono);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 700;
  line-height: 1.25;
  white-space: nowrap;
  will-change: transform;
}

.vis-badge.variant-target,
.vis-badge.variant-axis-x,
.vis-badge.variant-axis-y {
  box-shadow: 0 2px 8px rgba(0, 0, 0, 0.35);
}

.theme-dark .vis-badge.variant-callout,
.theme-dark .vis-badge.variant-measure {
  background: rgba(15, 21, 31, 0.94);
  color: #f1f5f9;
  box-shadow: 0 2px 10px rgba(0, 0, 0, 0.45);
}

.theme-light .vis-badge.variant-callout,
.theme-light .vis-badge.variant-measure {
  background: rgba(255, 255, 255, 0.96);
  color: #0f172a;
  box-shadow: 0 2px 8px rgba(15, 23, 42, 0.14);
}

.theme-dark .vis-badge.variant-point {
  padding: 0.08rem 0.34rem;
  background: rgba(8, 11, 16, 0.78);
  border-color: rgba(148, 163, 184, 0.18);
  color: #f1f5f9;
}

.theme-light .vis-badge.variant-point {
  padding: 0.08rem 0.34rem;
  background: rgba(255, 255, 255, 0.88);
  border-color: rgba(148, 163, 184, 0.42);
  color: #0f172a;
}

.vis-hud-controls {
  position: absolute;
  top: 0.55rem;
  right: 0.65rem;
  z-index: 6;
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
}

.hud-btn {
  padding: 0.22rem 0.58rem;
  min-height: 28px;
  border-radius: 6px;
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 700;
  line-height: 1.1;
  cursor: pointer;
  box-shadow: var(--shadow-sm);
  transition: background-color 120ms ease, border-color 120ms ease;
}

.hud-btn-icon {
  min-width: 28px;
  padding: 0.22rem 0.45rem;
  font-family: var(--font-mono);
}

.hud-btn:hover {
  background: var(--bg-hover);
  border-color: var(--text-muted);
}

.vis-hover-tooltip {
  position: absolute;
  left: 0;
  top: 0;
  z-index: 10;
  pointer-events: none;
  padding: 0.36rem 0.56rem;
  border-radius: 6px;
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-primary);
  box-shadow: var(--shadow-md);
  display: flex;
  flex-direction: column;
  gap: 0.1rem;
  max-width: 240px;
}

.tt-label {
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 700;
  color: var(--text-primary);
}

.tt-coords {
  font-family: var(--font-mono);
  font-size: max(0.75rem, var(--fs-meta));
  font-weight: 600;
  color: var(--accent-sky);
}

.tt-meta {
  font-size: max(0.75rem, var(--fs-meta));
  color: var(--text-muted);
}
</style>
