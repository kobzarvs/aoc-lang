import type { InputShape } from '../domain/schemas';

const DELIMITER_CANDIDATES = ['->', ': ', '..', '|', '@', '~', '=', ',', ';'];

export function computeInputShape(
  rawText: string,
  source: 'example' | 'personal' = 'example',
): InputShape {
  const normalized = rawText.replace(/\r/g, '').replace(/\n+$/, '');
  if (!normalized) {
    return {
      source,
      lineCount: 0,
      blockCount: 0,
      isRectangularGrid: false,
      isDigitGrid: false,
      isSingleLineCsvInts: false,
      avgIntsPerLine: 0,
      maxAbsInt: 0,
      hasNegativeInts: false,
      delimiterSignature: [],
    };
  }

  const blocks = normalized
    .split(/\n{2,}/)
    .map((b) => b.trim())
    .filter(Boolean);
  const lines = normalized.split('\n');
  const nonEmptyLines = lines.filter((l) => l.length > 0);
  const lineCount = nonEmptyLines.length;

  const firstLen = nonEmptyLines[0]?.length ?? 0;
  const allSameLen =
    lineCount >= 3 &&
    firstLen >= 3 &&
    nonEmptyLines.every((l) => l.length === firstLen) &&
    !nonEmptyLines.some((l) => /\s{2,}/.test(l));

  // Avoid mistaking short uniform numeric word lists (like "1000\n2000\n3000") for 2D grids
  // unless width >= 4 and contains grid symbols or digits across >= 4x4.
  const uniqueChars = new Set<string>();
  for (const line of nonEmptyLines) {
    for (const ch of line) uniqueChars.add(ch);
  }
  const sortedChars = Array.from(uniqueChars).sort();
  const isAllDigits = sortedChars.every((c) => c >= '0' && c <= '9');
  const hasGridSymbols = sortedChars.some((c) => '#.@SE^v<>O|+-~/\\'.includes(c));
  const isRectangularGrid =
    allSameLen &&
    (hasGridSymbols || (isAllDigits && firstLen >= 4 && lineCount >= 4) || (firstLen >= 5 && !sortedChars.includes(' ')));
  const isDigitGrid = isRectangularGrid && isAllDigits;

  const isSingleLineCsvInts =
    lineCount === 1 && /^-?\d+(?:,-?\d+){3,}$/.test(nonEmptyLines[0]?.trim() ?? '');

  let intCount = 0;
  let maxAbsInt = 0;
  let hasNegativeInts = false;
  const intMatches = normalized.match(/-?\d+/g) ?? [];
  for (const tok of intMatches) {
    intCount += 1;
    if (tok.startsWith('-')) hasNegativeInts = true;
    const absVal = Math.abs(Number(tok));
    if (Number.isFinite(absVal) && absVal > maxAbsInt) {
      maxAbsInt = absVal;
    }
  }

  const delimiterSignature = DELIMITER_CANDIDATES.filter((delim) => normalized.includes(delim));

  return {
    source,
    lineCount,
    blockCount: blocks.length,
    isRectangularGrid,
    gridWidth: isRectangularGrid ? firstLen : undefined,
    gridHeight: isRectangularGrid ? lineCount : undefined,
    gridCharset: isRectangularGrid ? sortedChars.slice(0, 24).join('') : undefined,
    isDigitGrid,
    isSingleLineCsvInts,
    avgIntsPerLine: lineCount > 0 ? Number((intCount / lineCount).toFixed(2)) : 0,
    maxAbsInt,
    hasNegativeInts,
    delimiterSignature,
  };
}
