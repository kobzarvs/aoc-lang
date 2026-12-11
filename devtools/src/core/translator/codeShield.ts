import { sanitizePuzzleHtml } from '../extractor/htmlSanitizer';

export type InlineSegment =
  | { kind: 'text'; text: string }
  | { kind: 'token'; html: string; text: string };

export interface ShieldedPayload {
  maskedText: string;
  codeTokens: Array<{ placeholder: string; html: string; text: string }>;
  tokenTag?: string;
  segments?: InlineSegment[];
  hasTranslatableText?: boolean;
}

export interface UnshieldResult {
  html: string;
  text: string;
  intact: boolean;
}

export interface GlossaryTerm {
  pattern: RegExp;
  en: string;
  ru: string;
}

export const DEFAULT_TOKEN_PREFIX = 'QZV';
export const TOKEN_SUFFIX = 'W';

const SHIELDABLE_EM_LITERAL_RE = /^[+-]?\d+(?:\.\d+)?(?:\s*[,:]\s*[+-]?\d+(?:\.\d+)?)*%?$/;
const SHIELDABLE_INLINE_TAGS = new Set(['code', 'kbd', 'var']);

export const AOC_RU_GLOSSARY: GlossaryTerm[] = [
  { pattern: /\byour puzzle input\b/gi, en: 'puzzle input', ru: 'входные данные задачи' },
  { pattern: /\bpuzzle input\b/gi, en: 'puzzle input', ru: 'входные данные' },
  { pattern: /\borthogonally adjacent\b/gi, en: 'orthogonally adjacent', ru: 'соседние по вертикали и горизонтали (4 направления)' },
  { pattern: /\bdiagonally adjacent\b/gi, en: 'diagonally adjacent', ru: 'соседние по диагонали' },
  { pattern: /\bcounterclockwise\b/gi, en: 'counterclockwise', ru: 'против часовой стрелки' },
  { pattern: /\bclockwise\b/gi, en: 'clockwise', ru: 'по часовой стрелке' },
  { pattern: /\bshortest path\b/gi, en: 'shortest path', ru: 'кратчайший путь' },
  { pattern: /\bfewest steps\b/gi, en: 'fewest steps', ru: 'наименьшее число шагов' },
  { pattern: /\bmanhattan distance\b/gi, en: 'Manhattan distance', ru: 'манхэттенское расстояние' },
  { pattern: /\binstruction pointer\b/gi, en: 'instruction pointer', ru: 'указатель инструкций (PC)' },
  { pattern: /\bstarting position\b/gi, en: 'starting position', ru: 'стартовая позиция' },
  { pattern: /\bgrid\b/gi, en: 'grid', ru: 'сетка (2D-карта)' },
  { pattern: /\brows?\b/gi, en: 'row', ru: 'строка' },
  { pattern: /\bcolumns?\b/gi, en: 'column', ru: 'столбец' },
  { pattern: /\bcoordinates?\b/gi, en: 'coordinate', ru: 'координата' },
  { pattern: /\bvertices\b/gi, en: 'vertices', ru: 'вершины' },
  { pattern: /\bvertex\b/gi, en: 'vertex', ru: 'вершина' },
  { pattern: /\bperimeter\b/gi, en: 'perimeter', ru: 'периметр' },
  { pattern: /\barea\b/gi, en: 'area', ru: 'площадь' },
  { pattern: /\branges?\b/gi, en: 'range', ru: 'диапазон (интервал)' },
  { pattern: /\boverlap(?:ping|s)?\b/gi, en: 'overlap', ru: 'пересечение' },
  { pattern: /\binclusive\b/gi, en: 'inclusive', ru: 'включительно' },
  { pattern: /\bopcode\b/gi, en: 'opcode', ru: 'код операции (опкод)' },
  { pattern: /\bregister\b/gi, en: 'register', ru: 'регистр' },
  { pattern: /\bmodulo\b/gi, en: 'modulo', ru: 'по модулю (%)' },
  { pattern: /\bproduct\b/gi, en: 'product', ru: 'произведение' },
  { pattern: /\bdistinct\b/gi, en: 'distinct', ru: 'различных (уникальных)' },
  { pattern: /\bsequence\b/gi, en: 'sequence', ru: 'последовательность' },
  { pattern: /\barrangements?\b/gi, en: 'arrangement', ru: 'вариант расстановки' },
  { pattern: /\bsquares?\b/gi, en: 'square', ru: 'квадрат' },
  { pattern: /\bcycles?\b/gi, en: 'cycle', ru: 'цикл' },
];

const RU_POST_FIXES: Array<[RegExp, string]> = [
  [/ваш ввод головоломки/gi, 'ваши входные данные'],
  [/входные данные головоломки/gi, 'входные данные задачи'],
  [/ввод головоломки/gi, 'входные данные задачи'],
  [/указатель команды/gi, 'указатель инструкций (PC)'],
  [/сетке головоломки/gi, 'сетке задачи'],
  [/ортогонально смежн/gi, 'соседн'],
];

export function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function escapeRegExp(raw: string): string {
  return raw.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function toCaseInsensitiveAsciiRegex(raw: string): string {
  let out = '';
  for (const ch of raw) {
    if (/[a-zA-Z]/.test(ch)) {
      out += `[${ch.toUpperCase()}${ch.toLowerCase()}]`;
    } else {
      out += escapeRegExp(ch);
    }
  }
  return out;
}

export function applyRuPostFixes(raw: string): string {
  let polished = raw;
  for (const [pattern, replacement] of RU_POST_FIXES) {
    polished = polished.replace(pattern, replacement);
  }
  return polished;
}

/**
 * Splits a prose segment into untouched boundary whitespace / unbalanced delimiter punctuation
 * (`prefix`, `suffix`) and the inner translatable `core`, so isolated segment translation never
 * drops stray parentheses or collapses spacing around inline `<code>` tokens.
 */
export function splitSegmentBoundaries(raw: string): {
  prefix: string;
  core: string;
  suffix: string;
} {
  const leadWs = /^\s*/.exec(raw)?.[0] ?? '';
  let prefix = leadWs;
  const rest = raw.slice(leadWs.length);

  const trailWs = /\s*$/.exec(rest)?.[0] ?? '';
  let suffix = trailWs;
  let core = rest.slice(0, rest.length - trailWs.length);

  // Peel leading closing delimiters and separator punctuation belonging to the preceding token
  // (e.g. `), crystals (` -> prefix `), `, core `crystals (`; `). (Robots...)` -> prefix `). `).
  const leadPunct = /^(?:[)\]},.;:!?]+\s*)+/.exec(core);
  if (leadPunct && leadPunct[0].length > 0) {
    prefix += leadPunct[0];
    core = core.slice(leadPunct[0].length);
  }

  // Peel trailing UNBALANCED opening delimiters belonging to the following token
  // (e.g. `paths (` -> core `paths`, suffix ` (`) while keeping balanced parens intact.
  const countChar = (s: string, ch: string): number => {
    let n = 0;
    for (let i = 0; i < s.length; i += 1) {
      if (s[i] === ch) n += 1;
    }
    return n;
  };
  const pairs: Array<[string, string]> = [
    ['(', ')'],
    ['[', ']'],
    ['{', '}'],
  ];
  let peeled = true;
  while (peeled && core.length > 0) {
    peeled = false;
    for (const [open, close] of pairs) {
      if (core.endsWith(open) && countChar(core, open) > countChar(core, close)) {
        const beforeOpen = core.slice(0, -1);
        const wsBefore = /\s*$/.exec(beforeOpen)?.[0] ?? '';
        suffix = wsBefore + open + suffix;
        core = beforeOpen.slice(0, beforeOpen.length - wsBefore.length);
        peeled = true;
        break;
      }
    }
  }

  return { prefix, core, suffix };
}

/**
 * Splits an inline HTML snippet into alternating translatable text segments and verbatim shielded
 * tokens (`<code>`, `<kbd>`, `<var>`, `<em><code>...</code></em>`, and pure numeric `<em>123</em>`).
 */
export function tokenizeInlineHtml(html: string): InlineSegment[] {
  const parser = new DOMParser();
  const doc = parser.parseFromString(`<div id="root">${html}</div>`, 'text/html');
  const root = doc.getElementById('root');
  if (!root) {
    const normalized = html.replace(/\s+/g, ' ').trim();
    return normalized ? [{ kind: 'text', text: normalized }] : [];
  }

  const rawSegments: InlineSegment[] = [];

  const pushText = (text: string): void => {
    if (!text) return;
    const prev = rawSegments[rawSegments.length - 1];
    if (prev && prev.kind === 'text') {
      prev.text += text;
    } else {
      rawSegments.push({ kind: 'text', text });
    }
  };

  const walk = (node: Node): void => {
    if (node.nodeType === 3) {
      pushText(node.textContent ?? '');
      return;
    }
    if (node.nodeType !== 1) return;
    const el = node as Element;
    const tag = el.tagName.toLowerCase();

    if (tag === 'br') {
      pushText(' ');
      return;
    }

    if (SHIELDABLE_INLINE_TAGS.has(tag)) {
      const rawText = el.textContent ?? '';
      if (rawText.length === 0) return;
      rawSegments.push({
        kind: 'token',
        html: sanitizePuzzleHtml(el.outerHTML),
        text: rawText,
      });
      return;
    }

    if (tag === 'em') {
      const nonWs = Array.from(el.childNodes).filter(
        (n) => !(n.nodeType === 3 && (n.textContent?.trim() ?? '') === ''),
      );
      if (
        nonWs.length === 1 &&
        nonWs[0]?.nodeType === 1 &&
        SHIELDABLE_INLINE_TAGS.has((nonWs[0] as Element).tagName.toLowerCase())
      ) {
        const rawText = el.textContent ?? '';
        if (rawText.length === 0) return;
        rawSegments.push({
          kind: 'token',
          html: sanitizePuzzleHtml(el.outerHTML),
          text: rawText,
        });
        return;
      }

      if (el.children.length === 0) {
        const rawText = el.textContent ?? '';
        const trimmed = rawText.trim();
        if (trimmed.length > 0 && SHIELDABLE_EM_LITERAL_RE.test(trimmed)) {
          rawSegments.push({
            kind: 'token',
            html: sanitizePuzzleHtml(el.outerHTML),
            text: rawText,
          });
          return;
        }
      }
    }

    for (const child of Array.from(el.childNodes)) {
      walk(child);
    }
  };

  walk(root);

  const normalized: InlineSegment[] = [];
  for (const seg of rawSegments) {
    if (seg.kind === 'text') {
      const collapsed = seg.text.replace(/\s+/g, ' ');
      if (collapsed.length > 0) {
        normalized.push({ kind: 'text', text: collapsed });
      }
    } else {
      normalized.push(seg);
    }
  }

  while (normalized.length > 0 && normalized[0]?.kind === 'text') {
    const trimmed = normalized[0].text.replace(/^\s+/, '');
    if (trimmed.length === 0) {
      normalized.shift();
    } else {
      normalized[0] = { kind: 'text', text: trimmed };
      break;
    }
  }

  while (normalized.length > 0 && normalized[normalized.length - 1]?.kind === 'text') {
    const lastIdx = normalized.length - 1;
    const trimmed = (normalized[lastIdx] as { kind: 'text'; text: string }).text.replace(/\s+$/, '');
    if (trimmed.length === 0) {
      normalized.pop();
    } else {
      normalized[lastIdx] = { kind: 'text', text: trimmed };
      break;
    }
  }

  return normalized;
}

/**
 * Replaces every `<code>...</code>`, `<em><code>...</code></em>`, and numeric `<em>123</em>`
 * inline highlight inside an HTML snippet with bracket-free, vowel-free, Cyrillic-homoglyph-free
 * ASCII placeholders (`QZV0W`, `QZV1W`, ...) so on-device NMT (Chrome TranslateKit) never strips
 * brackets or translates words inside placeholders.
 */
export function shieldInlineCode(html: string): ShieldedPayload {
  const segments = tokenizeInlineHtml(html);
  const codeTokens: Array<{ placeholder: string; html: string; text: string }> = [];

  // Н-28: choose an ASCII sentinel guaranteed absent from both raw HTML and decoded text/code literals
  const upperSource = `${html}\n${segments.map((s) => s.text).join('\n')}`.toUpperCase();
  let tokenTag = DEFAULT_TOKEN_PREFIX;
  while (upperSource.includes(tokenTag)) {
    tokenTag += 'V';
  }

  let maskedText = '';
  let hasTranslatableText = false;

  for (const seg of segments) {
    if (seg.kind === 'text') {
      maskedText += seg.text;
      if (/[a-zA-Z]/.test(seg.text)) {
        hasTranslatableText = true;
      }
    } else {
      const idx = codeTokens.length;
      const placeholder = `${tokenTag}${idx}${TOKEN_SUFFIX}`;
      codeTokens.push({
        placeholder,
        html: seg.html,
        text: seg.text,
      });
      maskedText += placeholder;
    }
  }

  return {
    maskedText,
    codeTokens,
    tokenTag,
    segments,
    hasTranslatableText,
  };
}

/**
 * Restores exact shielded tokens into translated prose, applies Russian AoC terminology polish,
 * and reports whether every placeholder survived translation intact (`intact === true`).
 */
export function unshieldTranslatedText(
  translatedMasked: string,
  codeTokens: ShieldedPayload['codeTokens'],
  tokenTag?: string,
): UnshieldResult {
  const polished = applyRuPostFixes(translatedMasked);

  if (codeTokens.length === 0) {
    return { html: escapeHtml(polished), text: polished, intact: true };
  }

  const firstPlaceholder = codeTokens[0]?.placeholder ?? '';
  const bracketedMatch = firstPlaceholder.match(/^\[\[([A-Z]+)_?0\]\]$/i);
  const compactMatch = firstPlaceholder.match(/^([A-Z]+)0([A-Z])$/i);

  const isLegacyBracketed = Boolean(bracketedMatch);
  const inferredPrefix =
    tokenTag ??
    bracketedMatch?.[1] ??
    compactMatch?.[1] ??
    DEFAULT_TOKEN_PREFIX;
  const inferredSuffix = isLegacyBracketed
    ? ''
    : (compactMatch?.[2] ?? TOKEN_SUFFIX);

  const safePrefix = escapeRegExp(inferredPrefix);
  const safeSuffix = escapeRegExp(inferredSuffix);
  const ciPrefix = toCaseInsensitiveAsciiRegex(inferredPrefix);
  const ciSuffix = toCaseInsensitiveAsciiRegex(inferredSuffix);

  // Н-28: single-pass replacement prevents cascading substitutions when code tokens contain
  // bracketed or sentinel-like text, and tolerates minor whitespace/hyphen/case NMT mutations.
  // Exact-case placeholders (`QZV2W`) may sit directly before glued suffixes (`<code>#</code>s`,
  // `<code>2</code>way`), while case/whitespace/dropped-suffix variants require a boundary so
  // fused tokens like `QZV0with` never steal `w` from `with` or report `intact: true`.
  const tokenRe = isLegacyBracketed
    ? new RegExp(`\\[{0,2}\\s*${safePrefix}\\s*[-_]?\\s*(\\d+)\\s*\\]{0,2}`, 'gi')
    : safeSuffix
      ? new RegExp(
          `${safePrefix}(\\d+)${safeSuffix}` +
            `|${ciPrefix}\\s*[-_]?\\s*(\\d+)(?:(?:\\s*[-_]\\s*|\\s+)?${ciSuffix}(?=${ciPrefix}|[^A-Za-z]|$)|(?=${ciPrefix}|[^A-Za-z0-9]|$))`,
          'g',
        )
      : new RegExp(`${ciPrefix}\\s*[-_]?\\s*(\\d+)(?=${ciPrefix}|[^A-Za-z0-9]|$)`, 'g');

  const htmlParts: string[] = [];
  const textParts: string[] = [];
  const unmatchedSegments: string[] = [];
  const matchedCounts = new Array<number>(codeTokens.length).fill(0);
  let hasOutOfRange = false;
  let cursor = 0;

  tokenRe.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = tokenRe.exec(polished)) !== null) {
    const start = match.index;
    const rawMatch = match[0];
    const rawIdx = match[1] ?? match[2] ?? '';

    if (start > cursor) {
      const chunk = polished.slice(cursor, start);
      unmatchedSegments.push(chunk);
      htmlParts.push(escapeHtml(chunk));
      textParts.push(chunk);
    }

    const idx = Number(rawIdx);
    const validIndex =
      Number.isInteger(idx) &&
      idx >= 0 &&
      idx < codeTokens.length &&
      String(idx) === rawIdx;

    if (validIndex) {
      const tok = codeTokens[idx]!;
      matchedCounts[idx] = (matchedCounts[idx] ?? 0) + 1;
      htmlParts.push(sanitizePuzzleHtml(tok.html));
      textParts.push(tok.text);
    } else {
      hasOutOfRange = true;
      unmatchedSegments.push(rawMatch);
      htmlParts.push(escapeHtml(rawMatch));
      textParts.push(rawMatch);
    }

    cursor = start + rawMatch.length;
    if (rawMatch.length === 0) {
      tokenRe.lastIndex += 1;
    }
  }

  if (cursor < polished.length) {
    const tail = polished.slice(cursor);
    unmatchedSegments.push(tail);
    htmlParts.push(escapeHtml(tail));
    textParts.push(tail);
  }

  const leftoverTagRe = new RegExp(safePrefix, 'i');
  const allMatchedOnce = matchedCounts.every((c) => c === 1);
  const hasLeftoverTag = unmatchedSegments.some((seg) => leftoverTagRe.test(seg));
  const intact = !hasOutOfRange && allMatchedOnce && !hasLeftoverTag;

  return {
    html: htmlParts.join(''),
    text: textParts.join(''),
    intact,
  };
}

/**
 * Detects leaked machine-translation placeholders in cached translations so corrupted entries
 * from earlier extension builds are never served back to the UI.
 */
export function hasLeakedPlaceholder(translatedText: string, originalHtml: string): boolean {
  for (const match of translatedText.matchAll(/\b(AOCCODEX*)[\s_-]*\d+/gi)) {
    const prefix = match[1];
    if (prefix && !new RegExp(escapeRegExp(prefix), 'i').test(originalHtml)) {
      return true;
    }
  }
  for (const match of translatedText.matchAll(/\b(QZV+)[\s_-]*\d+/gi)) {
    const prefix = match[1];
    if (prefix && !new RegExp(escapeRegExp(prefix), 'i').test(originalHtml)) {
      return true;
    }
  }
  if (/\[\[\s*C\d+\s*\]\]/i.test(translatedText) && !/\[\[\s*C\d+\s*\]\]/i.test(originalHtml)) {
    return true;
  }
  return false;
}

export function extractGlossaryHits(englishText: string): Array<{ en: string; ru: string }> {
  const seen = new Set<string>();
  const hits: Array<{ en: string; ru: string }> = [];
  for (const term of AOC_RU_GLOSSARY) {
    term.pattern.lastIndex = 0;
    if (term.pattern.test(englishText) && !seen.has(term.en)) {
      seen.add(term.en);
      hits.push({ en: term.en, ru: term.ru });
    }
  }
  return hits.slice(0, 8);
}
