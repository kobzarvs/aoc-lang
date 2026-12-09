export const THIN_SPACE = '\u2009';
export const MINUS_SIGN = '\u2212';

export interface FormatVisNumberOptions {
  signed?: boolean;
  maxDecimals?: number;
  separator?: string;
  asciiMinus?: boolean;
}

/**
 * Formats coordinates, axis ticks, and deltas with thin-space thousands grouping
 * (`18 726`, `14 000`, `+5 570`, `−165`), snapping floating-point near-integers
 * produced by Gaussian elimination (`18725.999999999996` -> `18 726`).
 */
export function formatVisNumber(value: number, opts: FormatVisNumberOptions = {}): string {
  if (!Number.isFinite(value)) {
    return String(value);
  }

  const maxDecimals = opts.maxDecimals ?? 2;
  const sep = opts.separator ?? THIN_SPACE;
  const minus = opts.asciiMinus ? '-' : MINUS_SIGN;

  let clean = Math.abs(value) < 1e-11 ? 0 : value;
  const nearestInt = Math.round(clean);
  if (Math.abs(clean - nearestInt) < 1e-7) {
    clean = Object.is(nearestInt, -0) ? 0 : nearestInt;
  }

  const signPrefix =
    clean < 0 ? minus : opts.signed && clean > 0 ? '+' : '';
  const absVal = Math.abs(clean);

  let fixed: string;
  if (Number.isInteger(absVal) || maxDecimals <= 0) {
    fixed = String(Math.round(absVal));
  } else {
    const factor = Math.pow(10, maxDecimals);
    const rounded = Math.round(absVal * factor) / factor;
    if (Math.abs(rounded - Math.round(rounded)) < 1e-9) {
      fixed = String(Math.round(rounded));
    } else {
      fixed = rounded.toFixed(maxDecimals).replace(/\.?0+$/, '');
    }
  }

  if (fixed === '0' && signPrefix === minus) {
    return '0';
  }

  const [intPart = '0', decPart] = fixed.split('.');
  const groupedInt =
    intPart.length >= 4 ? intPart.replace(/\B(?=(\d{3})+(?!\d))/g, sep) : intPart;

  return decPart ? `${signPrefix}${groupedInt}.${decPart}` : `${signPrefix}${groupedInt}`;
}

export function formatSignedVisNumber(value: number, maxDecimals = 2): string {
  return formatVisNumber(value, { signed: true, maxDecimals });
}

export function formatTickNumber(value: number, step: number): string {
  const stepAbs = Math.abs(step);
  let maxDecimals = 0;
  if (stepAbs > 0 && stepAbs < 1) {
    maxDecimals = Math.min(6, Math.max(1, Math.ceil(-Math.log10(stepAbs)) + 1));
  }
  return formatVisNumber(value, { maxDecimals });
}

export function formatPointCoords(x: number, y: number, maxDecimals = 2): string {
  return `(${formatVisNumber(x, { maxDecimals })}, ${formatVisNumber(y, { maxDecimals })})`;
}

export function formatArrowDeltaLabel(
  from: readonly [number, number],
  to: readonly [number, number],
  label?: string,
  delta?: boolean,
): string | null {
  const trimmed = label?.trim() ?? '';
  if (!delta) {
    return trimmed.length > 0 ? trimmed : null;
  }
  const dx = to[0] - from[0];
  const dy = to[1] - from[1];
  const deltaText = `${formatSignedVisNumber(dx)}, ${formatSignedVisNumber(dy)}`;
  return trimmed.length > 0 ? `${trimmed}: ${deltaText}` : deltaText;
}

export function formatMeasureLabel(
  a: readonly [number, number],
  b: readonly [number, number],
  label?: string,
): string {
  const trimmed = label?.trim() ?? '';
  if (trimmed.length > 0 && (trimmed.includes('Δ') || trimmed.includes('='))) {
    return trimmed;
  }
  const dx = b[0] - a[0];
  const dy = b[1] - a[1];
  const dist = Math.hypot(dx, dy);
  const distDisplay = dist >= 10 ? Math.round(dist) : dist;
  const metrics = `ΔX = ${formatSignedVisNumber(dx)}, ΔY = ${formatSignedVisNumber(dy)} (d ≈ ${formatVisNumber(distDisplay)})`;
  return trimmed.length > 0 ? `${trimmed} · ${metrics}` : metrics;
}
