import type { PlotViewport } from './camera2d';

export type BadgeStyleVariant =
  | 'axis-x'
  | 'axis-y'
  | 'target'
  | 'callout'
  | 'measure'
  | 'point';

export interface BadgeCandidate {
  id: string;
  text: string;
  anchorX: number;
  anchorY: number;
  variant: BadgeStyleVariant;
  priority: number;
  strokeColor: string;
  solidBg: string;
  solidFg: string;
  /** Optional preferred unit direction `(dx, dy)` in screen coordinates. */
  preferDir?: readonly [number, number];
}

export interface PlacedBadge extends BadgeCandidate {
  left: number;
  top: number;
  width: number;
  height: number;
}

interface ScreenRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

export const MAX_VISIBLE_BADGES = 64;

const CHAR_WIDTH_PX = 7.45;
const BADGE_HEIGHT_PX = 23;
const POINT_HEIGHT_PX = 21;

export function estimateBadgeSize(
  text: string,
  variant: BadgeStyleVariant,
): { width: number; height: number } {
  const padX = variant === 'point' ? 10 : 14;
  const width = Math.max(30, Math.ceil(text.length * CHAR_WIDTH_PX + padX));
  const height = variant === 'point' ? POINT_HEIGHT_PX : BADGE_HEIGHT_PX;
  return { width, height };
}

function overlapArea(a: ScreenRect, b: ScreenRect, margin = 2): number {
  const ox = Math.min(a.right + margin, b.right + margin) - Math.max(a.left - margin, b.left - margin);
  const oy = Math.min(a.bottom + margin, b.bottom + margin) - Math.max(a.top - margin, b.top - margin);
  if (ox <= 0 || oy <= 0) return 0;
  return ox * oy;
}

const CANDIDATE_DIRS: ReadonlyArray<readonly [number, number]> = [
  [1, 0],
  [0, -1],
  [0, 1],
  [-1, 0],
  [0.8, -0.8],
  [0.8, 0.8],
  [-0.8, -0.8],
  [-0.8, 0.8],
];

/**
 * Deterministic greedy collision-avoiding badge placer capped at `<= 64` visible pills.
 */
export function layoutBadges(
  candidates: readonly BadgeCandidate[],
  viewport: PlotViewport,
  pointObstacles: ReadonlyArray<readonly [number, number]> = [],
  maxBadges = MAX_VISIBLE_BADGES,
): PlacedBadge[] {
  const plotRight = viewport.plotLeft + viewport.plotWidth;
  const plotBottom = viewport.plotTop + viewport.plotHeight;

  const inView = candidates.filter((c) => {
    if (c.variant === 'axis-x') {
      return c.anchorX >= viewport.plotLeft - 8 && c.anchorX <= plotRight + 8;
    }
    if (c.variant === 'axis-y') {
      return c.anchorY >= viewport.plotTop - 8 && c.anchorY <= plotBottom + 8;
    }
    return (
      c.anchorX >= viewport.plotLeft - 28 &&
      c.anchorX <= plotRight + 28 &&
      c.anchorY >= viewport.plotTop - 28 &&
      c.anchorY <= plotBottom + 28
    );
  });

  const sorted = [...inView].sort((a, b) => {
    if (b.priority !== a.priority) return b.priority - a.priority;
    return a.id.localeCompare(b.id);
  });

  const placed: PlacedBadge[] = [];
  const occupied: ScreenRect[] = [];

  // Keep a small obstacle disc around up to 96 foreground anchor points so labels don't sit on dots
  const anchorObst: ScreenRect[] = pointObstacles.slice(0, 96).map(([px, py]) => ({
    left: px - 6,
    top: py - 6,
    right: px + 6,
    bottom: py + 6,
  }));

  for (const cand of sorted) {
    if (placed.length >= maxBadges) break;
    const { width, height } = estimateBadgeSize(cand.text, cand.variant);

    // Axis pills are pinned directly to their axis gutters
    if (cand.variant === 'axis-y') {
      const left = Math.max(2, viewport.plotLeft - width - 5);
      const top = Math.max(2, Math.min(viewport.height - height - 2, cand.anchorY - height * 0.5));
      const rect: ScreenRect = { left, top, right: left + width, bottom: top + height };
      occupied.push(rect);
      placed.push({ ...cand, left, top, width, height });
      continue;
    }

    if (cand.variant === 'axis-x') {
      const left = Math.max(
        viewport.plotLeft - width * 0.4,
        Math.min(viewport.width - width - 2, cand.anchorX - width * 0.5),
      );
      const top = Math.min(viewport.height - height - 1, plotBottom + 5);
      const rect: ScreenRect = { left, top, right: left + width, bottom: top + height };
      occupied.push(rect);
      placed.push({ ...cand, left, top, width, height });
      continue;
    }

    const baseDist = cand.variant === 'target' ? 15 : cand.variant === 'point' ? 13 : 15;
    const baseDirs: Array<readonly [number, number]> = cand.preferDir
      ? [cand.preferDir, ...CANDIDATE_DIRS]
      : [...CANDIDATE_DIRS];

    let bestRect: ScreenRect | null = null;
    let bestScore = Number.POSITIVE_INFINITY;

    outer: for (const ringScale of [1, 1.9]) {
      const dist = Math.round(baseDist * ringScale);
      for (let dIdx = 0; dIdx < baseDirs.length; dIdx += 1) {
        const [dx, dy] = baseDirs[dIdx]!;
        let left: number;
        let top: number;

        if (Math.abs(dx) > 0.4 && Math.abs(dy) < 0.35) {
          left = dx > 0 ? cand.anchorX + dist : cand.anchorX - width - dist;
          top = cand.anchorY - height * 0.5;
        } else if (Math.abs(dy) > 0.4 && Math.abs(dx) < 0.35) {
          left = cand.anchorX - width * 0.5;
          top = dy > 0 ? cand.anchorY + dist : cand.anchorY - height - dist;
        } else {
          left = dx >= 0 ? cand.anchorX + dist * 0.85 : cand.anchorX - width - dist * 0.85;
          top = dy >= 0 ? cand.anchorY + dist * 0.85 : cand.anchorY - height - dist * 0.85;
        }

        // Clamp within plot area in exact integer pixels with a soft penalty for clamping
        const clampedLeft = Math.round(
          Math.max(
            viewport.plotLeft + 3,
            Math.min(Math.max(viewport.plotLeft + 3, plotRight - width - 3), left),
          ),
        );
        const clampedTop = Math.round(
          Math.max(
            viewport.plotTop + 3,
            Math.min(Math.max(viewport.plotTop + 3, plotBottom - height - 3), top),
          ),
        );
        const clampPenalty = Math.hypot(clampedLeft - left, clampedTop - top) * 2.5;

        const rect: ScreenRect = {
          left: clampedLeft,
          top: clampedTop,
          right: clampedLeft + width,
          bottom: clampedTop + height,
        };

        let badgeOverlap = 0;
        for (const occ of occupied) {
          badgeOverlap += overlapArea(rect, occ, 3);
        }
        let dotOverlap = 0;
        for (const dot of anchorObst) {
          dotOverlap += overlapArea(rect, dot, 1);
        }

        const slotBias = dIdx * 8 + (ringScale > 1 ? 24 : 0);
        const score = badgeOverlap * 20 + dotOverlap * 3 + clampPenalty + slotBias;
        if (score < bestScore) {
          bestScore = score;
          bestRect = rect;
          if (badgeOverlap === 0 && dotOverlap === 0 && clampPenalty < 1) {
            break outer;
          }
        }
      }
    }

    if (!bestRect) continue;

    // Drop lower-priority overlapping point labels when severely crowded, keeping target/measure/active
    const maxAllowedScore = cand.priority >= 80 ? Number.POSITIVE_INFINITY : width * height * 5;
    if (bestScore > maxAllowedScore) {
      continue;
    }

    occupied.push(bestRect);
    placed.push({
      ...cand,
      left: Math.round(bestRect.left),
      top: Math.round(bestRect.top),
      width,
      height,
    });
  }

  return placed;
}
