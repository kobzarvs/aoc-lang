export type VisThemeMode = 'dark' | 'light';

export interface ResolvedVisColor {
  token: string;
  stroke: string;
  fillSoft: string;
  halo: string;
  /** Guaranteed >= 4.5:1 WCAG AA contrast with `#ffffff` (`solidPillFg`). */
  solidPillBg: string;
  solidPillFg: string;
}

export const DEFAULT_GROUP_COLOR_TOKENS = [
  'blue',
  'amber',
  'emerald',
  'purple',
  'cyan',
  'orange',
  'pink',
] as const;

interface SemanticSwatch {
  darkStroke: string;
  lightStroke: string;
  rgbDark: [number, number, number];
  rgbLight: [number, number, number];
  /** Pre-audited solid accent fill with contrast >= 4.8:1 against `#ffffff`. */
  solidBg: string;
}

const SEMANTIC_SWATCHES: Record<string, SemanticSwatch> = {
  blue: {
    darkStroke: '#60a5fa',
    lightStroke: '#2563eb',
    rgbDark: [96, 165, 250],
    rgbLight: [37, 99, 235],
    solidBg: '#2563eb', // 5.17:1 with #fff
  },
  amber: {
    darkStroke: '#fbbf24',
    lightStroke: '#d97706',
    rgbDark: [251, 191, 36],
    rgbLight: [217, 119, 6],
    solidBg: '#b45309', // 5.02:1 with #fff
  },
  emerald: {
    darkStroke: '#34d399',
    lightStroke: '#059669',
    rgbDark: [52, 211, 153],
    rgbLight: [5, 150, 105],
    solidBg: '#047857', // 5.48:1 with #fff
  },
  purple: {
    darkStroke: '#c084fc',
    lightStroke: '#7c3aed',
    rgbDark: [192, 132, 252],
    rgbLight: [124, 58, 237],
    solidBg: '#7c3aed', // 5.70:1 with #fff
  },
  cyan: {
    darkStroke: '#22d3ee',
    lightStroke: '#0891b2',
    rgbDark: [34, 211, 238],
    rgbLight: [8, 145, 178],
    solidBg: '#0e7490', // 5.36:1 with #fff
  },
  orange: {
    darkStroke: '#fb923c',
    lightStroke: '#ea580c',
    rgbDark: [251, 146, 60],
    rgbLight: [234, 88, 12],
    solidBg: '#c2410c', // 5.18:1 with #fff
  },
  pink: {
    darkStroke: '#f472b6',
    lightStroke: '#db2777',
    rgbDark: [244, 114, 182],
    rgbLight: [219, 39, 119],
    solidBg: '#be185d', // 6.03:1 with #fff
  },
  red: {
    darkStroke: '#f87171',
    lightStroke: '#dc2626',
    rgbDark: [248, 113, 113],
    rgbLight: [220, 38, 38],
    solidBg: '#dc2626', // 4.83:1 with #fff
  },
  muted: {
    darkStroke: '#64748b',
    lightStroke: '#64748b',
    rgbDark: [100, 116, 139],
    rgbLight: [100, 116, 139],
    solidBg: '#334155', // 10.0:1 with #fff
  },
  white: {
    darkStroke: '#e2e8f0',
    lightStroke: '#1e293b',
    rgbDark: [226, 232, 240],
    rgbLight: [30, 41, 59],
    solidBg: '#1e293b', // 13.5:1 with #fff
  },
};

const COLOR_ALIASES: Record<string, keyof typeof SEMANTIC_SWATCHES> = {
  blue: 'blue',
  sky: 'blue',
  indigo: 'blue',
  amber: 'amber',
  yellow: 'amber',
  gold: 'amber',
  emerald: 'emerald',
  green: 'emerald',
  teal: 'cyan',
  cyan: 'cyan',
  aqua: 'cyan',
  purple: 'purple',
  violet: 'purple',
  magenta: 'pink',
  pink: 'pink',
  rose: 'pink',
  orange: 'orange',
  red: 'red',
  coral: 'red',
  crimson: 'red',
  danger: 'red',
  muted: 'muted',
  gray: 'muted',
  grey: 'muted',
  slate: 'muted',
  dim: 'muted',
  white: 'white',
};

function parseHexOrRgb(raw: string): [number, number, number] | null {
  const s = raw.trim();
  if (s.startsWith('#')) {
    const hex = s.slice(1);
    if (/^[0-9a-fA-F]{3}$/.test(hex)) {
      return [
        Number.parseInt(hex[0]! + hex[0]!, 16),
        Number.parseInt(hex[1]! + hex[1]!, 16),
        Number.parseInt(hex[2]! + hex[2]!, 16),
      ];
    }
    if (/^[0-9a-fA-F]{6}$/.test(hex)) {
      return [
        Number.parseInt(hex.slice(0, 2), 16),
        Number.parseInt(hex.slice(2, 4), 16),
        Number.parseInt(hex.slice(4, 6), 16),
      ];
    }
  }
  const rgbMatch = s.match(
    /^rgba?\(\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)/i,
  );
  if (rgbMatch) {
    return [
      Math.max(0, Math.min(255, Math.round(Number(rgbMatch[1])))),
      Math.max(0, Math.min(255, Math.round(Number(rgbMatch[2])))),
      Math.max(0, Math.min(255, Math.round(Number(rgbMatch[3])))),
    ];
  }
  return null;
}

export function relativeLuminanceRgb([r, g, b]: readonly [number, number, number]): number {
  const lin = [r, g, b].map((c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * lin[0]! + 0.7152 * lin[1]! + 0.0722 * lin[2]!;
}

/**
 * Darkens an arbitrary RGB color until `#ffffff` foreground achieves >= 4.65:1 contrast.
 */
function ensureAccessibleSolidBg(rgb: readonly [number, number, number]): string {
  let [r, g, b] = rgb;
  let guard = 0;
  while (relativeLuminanceRgb([r, g, b]) > 0.175 && guard < 24) {
    r = Math.round(r * 0.86);
    g = Math.round(g * 0.86);
    b = Math.round(b * 0.86);
    guard += 1;
  }
  return `rgb(${r}, ${g}, ${b})`;
}

export function resolveVisColor(
  rawColor: string | undefined,
  theme: VisThemeMode,
  fallbackToken = 'blue',
): ResolvedVisColor {
  const trimmed = rawColor?.trim() ?? '';
  const key = trimmed.toLowerCase();
  const canonical =
    (key ? COLOR_ALIASES[key] : undefined) ??
    (trimmed ? undefined : (COLOR_ALIASES[fallbackToken.toLowerCase()] ?? 'blue'));

  if (canonical) {
    const sw = SEMANTIC_SWATCHES[canonical]!;
    const rgb = theme === 'dark' ? sw.rgbDark : sw.rgbLight;
    return {
      token: canonical,
      stroke: theme === 'dark' ? sw.darkStroke : sw.lightStroke,
      fillSoft: `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${theme === 'dark' ? 0.18 : 0.15})`,
      halo: `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, ${theme === 'dark' ? 0.28 : 0.22})`,
      solidPillBg: sw.solidBg,
      solidPillFg: '#ffffff',
    };
  }

  const parsed = parseHexOrRgb(trimmed);
  if (parsed) {
    return {
      token: trimmed,
      stroke: trimmed,
      fillSoft: `rgba(${parsed[0]}, ${parsed[1]}, ${parsed[2]}, 0.18)`,
      halo: `rgba(${parsed[0]}, ${parsed[1]}, ${parsed[2]}, 0.28)`,
      solidPillBg: ensureAccessibleSolidBg(parsed),
      solidPillFg: '#ffffff',
    };
  }

  // Fallback for unknown named CSS colors
  const fallback = SEMANTIC_SWATCHES.blue!;
  const rgb = theme === 'dark' ? fallback.rgbDark : fallback.rgbLight;
  return {
    token: trimmed || 'blue',
    stroke: trimmed || (theme === 'dark' ? fallback.darkStroke : fallback.lightStroke),
    fillSoft: `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, 0.18)`,
    halo: `rgba(${rgb[0]}, ${rgb[1]}, ${rgb[2]}, 0.28)`,
    solidPillBg: fallback.solidBg,
    solidPillFg: '#ffffff',
  };
}

export interface CanvasSurfacePalette {
  canvasBg: string;
  plotBg: string;
  gridLine: string;
  gridBorder: string;
  tickText: string;
  bgPointFill: string;
  gridCellBorder: string;
  gridCharText: string;
}

export function getCanvasSurfacePalette(theme: VisThemeMode): CanvasSurfacePalette {
  if (theme === 'light') {
    return {
      canvasBg: '#f8fafc',
      plotBg: '#ffffff',
      gridLine: 'rgba(148, 163, 184, 0.28)',
      gridBorder: 'rgba(100, 116, 139, 0.45)',
      tickText: '#475569',
      bgPointFill: 'rgba(100, 116, 139, 0.35)',
      gridCellBorder: 'rgba(148, 163, 184, 0.24)',
      gridCharText: '#0f172a',
    };
  }
  return {
    canvasBg: '#080b10',
    plotBg: '#0b0f17',
    gridLine: 'rgba(148, 163, 184, 0.11)',
    gridBorder: 'rgba(148, 163, 184, 0.24)',
    tickText: '#8ea1b8',
    bgPointFill: 'rgba(148, 163, 184, 0.34)',
    gridCellBorder: 'rgba(148, 163, 184, 0.12)',
    gridCharText: '#e2e8f0',
  };
}

function lerpChannel(a: number, b: number, t: number): number {
  return Math.round(a + (b - a) * t);
}

function sampleGradient(
  stops: ReadonlyArray<readonly [number, number, number]>,
  tRaw: number,
): string {
  const t = Math.max(0, Math.min(1, tRaw));
  const scaled = t * (stops.length - 1);
  const idx = Math.min(stops.length - 2, Math.floor(scaled));
  const frac = scaled - idx;
  const c0 = stops[idx]!;
  const c1 = stops[idx + 1]!;
  return `rgb(${lerpChannel(c0[0], c1[0], frac)}, ${lerpChannel(c0[1], c1[1], frac)}, ${lerpChannel(c0[2], c1[2], frac)})`;
}

const ELEVATION_STOPS_DARK: ReadonlyArray<readonly [number, number, number]> = [
  [15, 52, 96],
  [17, 112, 108],
  [64, 152, 87],
  [184, 156, 62],
  [208, 110, 74],
];

const ELEVATION_STOPS_LIGHT: ReadonlyArray<readonly [number, number, number]> = [
  [186, 230, 253],
  [134, 239, 172],
  [190, 242, 100],
  [253, 224, 71],
  [253, 164, 175],
];

const HEAT_STOPS_DARK: ReadonlyArray<readonly [number, number, number]> = [
  [22, 18, 58],
  [88, 28, 135],
  [185, 28, 92],
  [234, 88, 12],
  [251, 191, 36],
];

const HEAT_STOPS_LIGHT: ReadonlyArray<readonly [number, number, number]> = [
  [224, 231, 255],
  [196, 181, 253],
  [244, 114, 182],
  [251, 146, 60],
  [239, 68, 68],
];

function charNormalizedLevel(ch: string): number | null {
  if (ch >= '0' && ch <= '9') {
    return (ch.charCodeAt(0) - 48) / 9;
  }
  if (ch === 'S') return 0;
  if (ch === 'E') return 1;
  if (ch >= 'a' && ch <= 'z') {
    return (ch.charCodeAt(0) - 97) / 25;
  }
  if (ch >= 'A' && ch <= 'Z') {
    return (ch.charCodeAt(0) - 65) / 25;
  }
  return null;
}

export function resolveGridTileFill(
  ch: string,
  palette: string | Record<string, string> | undefined,
  theme: VisThemeMode,
): string {
  if (palette && typeof palette === 'object') {
    const custom = palette[ch];
    if (custom) {
      return resolveVisColor(custom, theme).stroke;
    }
  }

  const mode = typeof palette === 'string' ? palette.toLowerCase() : 'terrain';
  if (mode === 'elevation') {
    const lvl = charNormalizedLevel(ch);
    if (lvl !== null) {
      return sampleGradient(
        theme === 'dark' ? ELEVATION_STOPS_DARK : ELEVATION_STOPS_LIGHT,
        lvl,
      );
    }
  } else if (mode === 'heat') {
    const lvl = charNormalizedLevel(ch);
    if (lvl !== null) {
      return sampleGradient(theme === 'dark' ? HEAT_STOPS_DARK : HEAT_STOPS_LIGHT, lvl);
    }
  }

  // Default 'terrain' palette for AoC ASCII maps
  switch (ch) {
    case '#':
      return theme === 'dark' ? '#273548' : '#94a3b8';
    case '.':
    case ' ':
      return theme === 'dark' ? '#0e1520' : '#f8fafc';
    case 'S':
    case '@':
      return theme === 'dark' ? 'rgba(52, 211, 153, 0.34)' : 'rgba(5, 150, 105, 0.25)';
    case 'E':
    case 'G':
    case 'X':
      return theme === 'dark' ? 'rgba(248, 113, 113, 0.36)' : 'rgba(220, 38, 38, 0.25)';
    case 'O':
    case 'o':
    case '*':
      return theme === 'dark' ? 'rgba(251, 191, 36, 0.3)' : 'rgba(217, 119, 6, 0.24)';
    case '~':
    case 'w':
      return theme === 'dark' ? 'rgba(56, 189, 248, 0.24)' : 'rgba(14, 165, 233, 0.22)';
    case '^':
    case 'v':
    case '<':
    case '>':
      return theme === 'dark' ? 'rgba(34, 211, 238, 0.22)' : 'rgba(8, 145, 178, 0.18)';
    default: {
      if (ch >= '0' && ch <= '9') {
        const t = (ch.charCodeAt(0) - 48) / 9;
        return theme === 'dark'
          ? `rgba(96, 165, 250, ${(0.08 + t * 0.28).toFixed(2)})`
          : `rgba(37, 99, 235, ${(0.06 + t * 0.24).toFixed(2)})`;
      }
      return theme === 'dark' ? '#141e2d' : '#e2e8f0';
    }
  }
}
