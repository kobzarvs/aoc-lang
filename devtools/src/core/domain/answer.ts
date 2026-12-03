const ANSWER_PREFIX_RE = /^(?:part\s*[12]|p[12]|ответ|answer|result)\s*[:=-]\s*/i;

export interface AsciiGridDetection {
  rows: string[];
  width: number;
  height: number;
  onChars: Set<string>;
}

/**
 * Extracts the candidate answer token from a part's raw stdout:
 * - Takes the last non-empty line.
 * - Strips optional label prefixes like `part1:`, `Part 2 =`, `Ответ:`.
 */
export function normalizeAnswerOutput(rawOutput: string | null | undefined): string | null {
  if (!rawOutput) return null;
  const lines = rawOutput
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0);
  const last = lines[lines.length - 1];
  if (!last) return null;

  const stripped = last.replace(ANSWER_PREFIX_RE, '').trim();
  return stripped.length > 0 ? stripped : last;
}

/**
 * Compares an actual normalized answer against an expected test answer.
 */
export function compareAnswers(actual: string | null, expected: string | undefined): boolean {
  if (actual === null || expected === undefined) return false;
  return actual.trim() === expected.trim();
}

/**
 * Detects multi-line ASCII-art pixel banners (e.g. AoC 2016/08, 2018/10, 2019/08,
 * 2019/11, 2021/13, 2022/10) composed primarily of `#`, `.`, `@`, `█`, and spaces.
 */
export function detectAsciiGrid(rawOutput: string | null | undefined): AsciiGridDetection | null {
  if (!rawOutput) return null;
  const rawLines = rawOutput.replace(/\r/g, '').split('\n');
  while (rawLines.length > 0 && rawLines[0]?.trim() === '') rawLines.shift();
  while (rawLines.length > 0 && rawLines[rawLines.length - 1]?.trim() === '') rawLines.pop();

  if (rawLines.length < 5 || rawLines.length > 40) return null;

  const maxWidth = Math.max(...rawLines.map((l) => l.length));
  if (maxWidth < 4 || maxWidth > 160) return null;

  const padded = rawLines.map((l) => l.padEnd(maxWidth, ' '));
  let gridCharCount = 0;
  let totalChars = 0;
  let litCount = 0;
  const onChars = new Set<string>();

  for (const line of padded) {
    for (const ch of line) {
      totalChars += 1;
      if (ch === '#' || ch === '@' || ch === '█' || ch === '▓' || ch === '*') {
        gridCharCount += 1;
        litCount += 1;
        onChars.add(ch);
      } else if (ch === '.' || ch === ' ' || ch === '_' || ch === '-') {
        gridCharCount += 1;
      }
    }
  }

  if (totalChars === 0 || litCount < 6) return null;
  if (gridCharCount / totalChars < 0.9) return null;

  return {
    rows: padded,
    width: maxWidth,
    height: padded.length,
    onChars,
  };
}
