import { sanitizePuzzleHtml } from '../extractor/htmlSanitizer';

export interface ShieldedPayload {
  maskedText: string;
  codeTokens: Array<{ placeholder: string; html: string; text: string }>;
}

export interface GlossaryTerm {
  pattern: RegExp;
  en: string;
  ru: string;
}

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

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

/**
 * Replaces every `<code>...</code>` and `<em>...</em>` inline code highlight inside an HTML
 * snippet with opaque ASCII placeholders (`[[CODE_0]]`) so translators never corrupt literals,
 * variable names, coordinates, or puzzle tokens.
 */
export function shieldInlineCode(html: string): ShieldedPayload {
  const parser = new DOMParser();
  const doc = parser.parseFromString(`<div id="root">${html}</div>`, 'text/html');
  const root = doc.getElementById('root');
  const codeTokens: Array<{ placeholder: string; html: string; text: string }> = [];

  if (!root) {
    return { maskedText: html, codeTokens };
  }

  const walk = (node: Node): string => {
    if (node.nodeType === 3) {
      return node.textContent ?? '';
    }
    if (node.nodeType !== 1) return '';
    const el = node as Element;
    const tag = el.tagName.toLowerCase();

    if (tag === 'code') {
      const idx = codeTokens.length;
      const placeholder = `[[C${idx}]]`;
      codeTokens.push({
        placeholder,
        html: sanitizePuzzleHtml(el.outerHTML),
        text: el.textContent ?? '',
      });
      return placeholder;
    }

    if (tag === 'em') {
      const nonWs = Array.from(el.childNodes).filter(
        (n) => !(n.nodeType === 3 && (n.textContent?.trim() ?? '') === ''),
      );
      if (nonWs.length === 1 && nonWs[0]?.nodeType === 1 && (nonWs[0] as Element).tagName.toLowerCase() === 'code') {
        const idx = codeTokens.length;
        const placeholder = `[[C${idx}]]`;
        codeTokens.push({
          placeholder,
          html: sanitizePuzzleHtml(el.outerHTML),
          text: el.textContent ?? '',
        });
        return placeholder;
      }
    }

    let out = '';
    for (const child of Array.from(el.childNodes)) {
      out += walk(child);
    }
    return out;
  };

  const maskedText = walk(root).replace(/\s+/g, ' ').trim();
  return { maskedText, codeTokens };
}

/**
 * Restores exact `<code>` tokens into translated prose and applies Russian AoC terminology polish.
 */
export function unshieldTranslatedText(
  translatedMasked: string,
  codeTokens: ShieldedPayload['codeTokens'],
): { html: string; text: string } {
  let polished = translatedMasked;
  for (const [pattern, replacement] of RU_POST_FIXES) {
    polished = polished.replace(pattern, replacement);
  }

  let html = escapeHtml(polished);
  let text = polished;

  for (let i = 0; i < codeTokens.length; i += 1) {
    const tok = codeTokens[i]!;
    const sanitizedTokHtml = sanitizePuzzleHtml(tok.html);
    // Handle minor whitespace insertion by machine translators around brackets: `[[ C0 ]]`
    const fuzzyRe = new RegExp(`\\[\\s*\\[\\s*C${i}\\s*\\]\\s*\\]`, 'gi');
    // Callback avoids String.prototype.replace interpreting `$&`, `$'`, `$$` inside inline code
    html = html.replace(fuzzyRe, () => sanitizedTokHtml);
    text = text.replace(fuzzyRe, () => tok.text);
  }

  return { html, text };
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
