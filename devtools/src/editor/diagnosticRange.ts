const MULTI_CHAR_OPS = [
  '|?>>',
  '|>>',
  '|?>',
  '|>',
  '..=',
  '..',
  '==',
  '!=',
  '<=',
  '>=',
  '=>',
  '??',
  '++',
  '--',
  '+=',
  '-=',
  '*=',
  '/=',
  '%=',
  '<<',
  '>>',
  '::',
  '->',
] as const;

/**
 * Convert a 1-based Unicode scalar column (as emitted by aoclang-core)
 * to a UTF-16 code-unit offset inside `lineText`.
 */
function charColToUtf16Offset(lineText: string, col: number): number {
  const targetChars = Math.max(0, col - 1);
  let chars = 0;
  let offset = 0;
  while (offset < lineText.length && chars < targetChars) {
    const cp = lineText.codePointAt(offset);
    offset += cp !== undefined && cp > 0xffff ? 2 : 1;
    chars += 1;
  }
  return offset;
}

/**
 * Find the end offset of code on `lineText`, stripping trailing `// ...`
 * comments (outside string literals) and trailing whitespace.
 */
function codeEndOffset(lineText: string): number {
  let quote: '"' | "'" | null = null;
  let end = lineText.length;
  for (let i = 0; i < lineText.length; i += 1) {
    const ch = lineText[i]!;
    if (quote !== null) {
      if (ch === '\\') {
        i += 1;
        continue;
      }
      if (ch === quote) {
        quote = null;
      }
      continue;
    }
    if (ch === '"' || ch === "'") {
      quote = ch;
      continue;
    }
    if (ch === '/' && lineText[i + 1] === '/') {
      end = i;
      break;
    }
  }
  while (end > 0 && /\s/.test(lineText[end - 1]!)) {
    end -= 1;
  }
  return end;
}

/**
 * Length (in UTF-16 code units) of the syntactic token starting at `start`.
 */
function tokenLenAt(lineText: string, start: number): number {
  if (start >= lineText.length) return 0;
  const rest = lineText.slice(start);
  const first = rest[0]!;

  if (first === '"' || first === "'") {
    let i = 1;
    while (i < rest.length) {
      const ch = rest[i]!;
      if (ch === '\\') {
        i += 2;
        continue;
      }
      if (ch === first) {
        return i + 1;
      }
      i += 1;
    }
    return rest.length;
  }

  const ident = /^[\p{L}_][\p{L}\p{N}_]*!?/u.exec(rest);
  if (ident) return ident[0].length;

  const num = /^[0-9][0-9A-Za-z_]*(?:\.(?!\.)[0-9A-Za-z_]*)?/.exec(rest);
  if (num) return num[0].length;

  for (const op of MULTI_CHAR_OPS) {
    if (rest.startsWith(op)) return op.length;
  }

  const cp = rest.codePointAt(0);
  return cp !== undefined && cp > 0xffff ? 2 : 1;
}

/**
 * Compute a tight `[from, to]` CodeMirror underline range for a diagnostic on a
 * single line: highlights only the offending token when `col` is known, or the
 * trimmed code portion (excluding leading whitespace and trailing `//` comments)
 * for line-level diagnostics.
 */
export function computeDiagnosticRange(
  lineFrom: number,
  lineText: string,
  col?: number,
): { from: number; to: number } {
  if (col && col > 0) {
    let start = charColToUtf16Offset(lineText, col);
    if (start >= lineText.length) {
      const end = lineText.length;
      const fallbackStart = end > 0 ? end - 1 : 0;
      return { from: lineFrom + fallbackStart, to: lineFrom + end };
    }
    const len = Math.max(1, tokenLenAt(lineText, start));
    const end = Math.min(lineText.length, start + len);
    return { from: lineFrom + start, to: lineFrom + end };
  }

  const codeEnd = codeEndOffset(lineText);
  let start = 0;
  while (start < codeEnd && /\s/.test(lineText[start]!)) {
    start += 1;
  }
  if (start < codeEnd) {
    return { from: lineFrom + start, to: lineFrom + codeEnd };
  }
  return { from: lineFrom, to: lineFrom + lineText.length };
}
