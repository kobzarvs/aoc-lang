import type { PurifiedBrief, TranslatedBlock } from '../domain/schemas';

export interface FormatBriefOptions {
  viewMode?: 'ru' | 'en';
  translatedBlocks?: Record<string, TranslatedBlock>;
}

function getNonWhitespaceChildren(el: Element): ChildNode[] {
  return Array.from(el.childNodes).filter(
    (node) => !(node.nodeType === 3 && (node.textContent?.trim() ?? '') === ''),
  );
}

function wrapInlineCode(raw: string): string {
  const runs = raw.match(/`+/g);
  const maxRun = runs ? Math.max(...runs.map((r) => r.length)) : 0;
  const fence = '`'.repeat(maxRun + 1);
  const needsSpacePadding =
    maxRun > 0 ||
    raw.startsWith('`') ||
    raw.endsWith('`') ||
    (raw.length > 1 && raw.startsWith(' ') && raw.endsWith(' ') && raw.trim().length > 0);
  return needsSpacePadding ? `${fence} ${raw} ${fence}` : `${fence}${raw}${fence}`;
}

function wrapFencedCodeBlock(raw: string, indent = ''): string {
  const normalized = raw.replace(/\r\n/g, '\n').replace(/\n$/, '');
  const runs = normalized.match(/`{3,}/g);
  const maxRun = runs ? Math.max(...runs.map((r) => r.length)) : 0;
  const fence = '`'.repeat(Math.max(3, maxRun + 1));
  const lines = normalized.split('\n');
  return [
    `${indent}${fence}text`,
    ...lines.map((line) => (line.length > 0 ? `${indent}${line}` : '')),
    `${indent}${fence}`,
  ].join('\n');
}

function wrapEmphasis(inner: string, marker: '**' | '*'): string {
  const trimmed = inner.trim();
  if (!trimmed) return inner;
  const leadWs = /^\s*/.exec(inner)?.[0] ?? '';
  const trailWs = /\s*$/.exec(inner)?.[0] ?? '';
  return `${leadWs}${marker}${trimmed}${marker}${trailWs}`;
}

function extractPreText(html: string): string {
  const parser = new DOMParser();
  const doc = parser.parseFromString(`<pre id="aoc-md-pre">${html}</pre>`, 'text/html');
  const pre = doc.getElementById('aoc-md-pre');
  return pre?.textContent ?? html;
}

function renderInlineNodesToMarkdown(
  nodes: ChildNode[],
  state: { insideBold: boolean; insideItalic: boolean },
): string {
  let out = '';

  for (const node of nodes) {
    if (node.nodeType === 3) {
      const raw = node.textContent ?? '';
      out += raw.replace(/\s+/g, ' ');
      continue;
    }
    if (node.nodeType !== 1) continue;

    const el = node as Element;
    const tag = el.tagName.toLowerCase();

    if (tag === 'br') {
      out += '\n';
      continue;
    }

    if (tag === 'code' || tag === 'kbd' || tag === 'var') {
      const text = el.textContent ?? '';
      if (text.length === 0) continue;
      const nonWs = getNonWhitespaceChildren(el);
      const soleTag =
        nonWs.length === 1 && nonWs[0]?.nodeType === 1
          ? (nonWs[0] as Element).tagName.toLowerCase()
          : null;
      const isEmphasizedCode = soleTag === 'em' || soleTag === 'strong' || soleTag === 'b';
      const codeMd = wrapInlineCode(text);
      out += isEmphasizedCode && !state.insideBold ? `**${codeMd}**` : codeMd;
      continue;
    }

    if (tag === 'em' || tag === 'strong' || tag === 'b') {
      const nonWs = getNonWhitespaceChildren(el);
      const soleTag =
        nonWs.length === 1 && nonWs[0]?.nodeType === 1
          ? (nonWs[0] as Element).tagName.toLowerCase()
          : null;
      if (soleTag === 'code' || soleTag === 'kbd' || soleTag === 'var') {
        const text = (nonWs[0] as Element).textContent ?? '';
        if (text.length === 0) continue;
        const codeMd = wrapInlineCode(text);
        out += state.insideBold ? codeMd : `**${codeMd}**`;
        continue;
      }

      const inner = renderInlineNodesToMarkdown(Array.from(el.childNodes), {
        ...state,
        insideBold: true,
      });
      out += state.insideBold ? inner : wrapEmphasis(inner, '**');
      continue;
    }

    if (tag === 'i') {
      const inner = renderInlineNodesToMarkdown(Array.from(el.childNodes), {
        ...state,
        insideItalic: true,
      });
      out += state.insideItalic ? inner : wrapEmphasis(inner, '*');
      continue;
    }

    if (tag === 'sup') {
      const inner = renderInlineNodesToMarkdown(Array.from(el.childNodes), state).trim();
      if (inner) out += `^${inner}`;
      continue;
    }

    if (tag === 'sub') {
      const inner = renderInlineNodesToMarkdown(Array.from(el.childNodes), state).trim();
      if (inner) out += `_${inner}`;
      continue;
    }

    out += renderInlineNodesToMarkdown(Array.from(el.childNodes), state);
  }

  return out;
}

type InlineMarkdownChunk = { kind: 'text' | 'code'; text: string };

function splitInlineCodeSpans(raw: string): InlineMarkdownChunk[] {
  const chunks: InlineMarkdownChunk[] = [];
  let textStart = 0;
  let i = 0;

  const flushText = (end: number): void => {
    if (end > textStart) {
      chunks.push({ kind: 'text', text: raw.slice(textStart, end) });
    }
  };

  while (i < raw.length) {
    if (raw[i] !== '`') {
      i += 1;
      continue;
    }
    let runEnd = i;
    while (runEnd < raw.length && raw[runEnd] === '`') {
      runEnd += 1;
    }
    const tickLen = runEnd - i;

    let closeStart = -1;
    let j = runEnd;
    while (j < raw.length) {
      if (raw[j] !== '`') {
        j += 1;
        continue;
      }
      let closeEnd = j;
      while (closeEnd < raw.length && raw[closeEnd] === '`') {
        closeEnd += 1;
      }
      if (closeEnd - j === tickLen) {
        closeStart = j;
        break;
      }
      j = closeEnd;
    }

    if (closeStart !== -1) {
      flushText(i);
      const spanEnd = closeStart + tickLen;
      chunks.push({ kind: 'code', text: raw.slice(i, spanEnd) });
      i = spanEnd;
      textStart = spanEnd;
    } else {
      i = runEnd;
    }
  }

  flushText(raw.length);
  return chunks;
}

function cleanInlineMarkdown(raw: string): string {
  const chunks = splitInlineCodeSpans(raw);
  const lines: InlineMarkdownChunk[][] = [[]];
  for (const chunk of chunks) {
    if (chunk.kind === 'code') {
      lines[lines.length - 1]!.push(chunk);
      continue;
    }
    const parts = chunk.text.split('\n');
    for (let p = 0; p < parts.length; p += 1) {
      if (p > 0) {
        lines.push([]);
      }
      const collapsed = parts[p]!.replace(/[ \t]{2,}/g, ' ');
      if (collapsed.length > 0) {
        lines[lines.length - 1]!.push({ kind: 'text', text: collapsed });
      }
    }
  }

  const cleanedLines = lines.map((lineChunks) => {
    if (lineChunks.length === 0) return '';
    const first = lineChunks[0]!;
    if (first.kind === 'text') {
      first.text = first.text.replace(/^[ \t]+/, '');
    }
    const last = lineChunks[lineChunks.length - 1]!;
    if (last.kind === 'text') {
      last.text = last.text.replace(/[ \t]+$/, '');
    }
    return lineChunks.map((c) => c.text).join('');
  });

  let start = 0;
  while (start < cleanedLines.length && cleanedLines[start] === '') {
    start += 1;
  }
  let end = cleanedLines.length;
  while (end > start && cleanedLines[end - 1] === '') {
    end -= 1;
  }
  return cleanedLines.slice(start, end).join('\n');
}

function htmlParagraphToMarkdown(html: string): string {
  const parser = new DOMParser();
  const doc = parser.parseFromString(`<div id="aoc-md-root">${html}</div>`, 'text/html');
  const root = doc.getElementById('aoc-md-root');
  if (!root) return html.trim();
  const md = renderInlineNodesToMarkdown(Array.from(root.childNodes), {
    insideBold: false,
    insideItalic: false,
  });
  return cleanInlineMarkdown(md);
}

function renderListElementToMarkdown(listEl: Element, indent = ''): string {
  const isOrdered = listEl.tagName.toLowerCase() === 'ol';
  const startAttr = isOrdered ? Number.parseInt(listEl.getAttribute('start') ?? '', 10) : 1;
  const startNum = Number.isInteger(startAttr) && startAttr >= 0 ? startAttr : 1;
  const items = Array.from(listEl.children).filter((el) => el.tagName.toLowerCase() === 'li');
  const lines: string[] = [];

  for (let idx = 0; idx < items.length; idx += 1) {
    const li = items[idx]!;
    const inlineClone = li.cloneNode(true) as Element;
    const nestedBlocks: Array<{ kind: 'list'; el: Element } | { kind: 'pre'; text: string }> = [];

    for (const child of Array.from(inlineClone.children)) {
      const tag = child.tagName.toLowerCase();
      if (tag === 'ul' || tag === 'ol') {
        nestedBlocks.push({ kind: 'list', el: child });
        child.remove();
      } else if (tag === 'pre') {
        nestedBlocks.push({ kind: 'pre', text: child.textContent ?? '' });
        child.remove();
      }
    }

    const inlineMd = cleanInlineMarkdown(
      renderInlineNodesToMarkdown(Array.from(inlineClone.childNodes), {
        insideBold: false,
        insideItalic: false,
      }),
    );
    const bullet = isOrdered ? `${startNum + idx}.` : '-';
    const itemChildIndent = `${indent}${' '.repeat(bullet.length + 1)}`;

    if (inlineMd) {
      const itemLines = inlineMd.split('\n');
      lines.push(`${indent}${bullet} ${itemLines[0]}`);
      for (let i = 1; i < itemLines.length; i += 1) {
        lines.push(itemLines[i] ? `${itemChildIndent}${itemLines[i]}` : '');
      }
    } else if (nestedBlocks.length > 0) {
      lines.push(`${indent}${bullet}`);
    }

    for (const nested of nestedBlocks) {
      if (nested.kind === 'pre') {
        lines.push('');
        lines.push(wrapFencedCodeBlock(nested.text, itemChildIndent));
      } else {
        const subMd = renderListElementToMarkdown(nested.el, itemChildIndent);
        if (subMd) {
          lines.push(subMd);
        }
      }
    }
  }

  return lines.join('\n');
}

function htmlListToMarkdown(tag: 'ul' | 'ol', html: string): string {
  const parser = new DOMParser();
  const doc = parser.parseFromString(`<${tag}>${html}</${tag}>`, 'text/html');
  const listEl = doc.body.firstElementChild;
  if (!listEl) return '';
  return renderListElementToMarkdown(listEl, '');
}

/**
 * Formats a purified Advent of Code brief (strictly excluding all `lore-group` elf fluff,
 * epilogues, and Easter egg tooltips) into clean Markdown with fenced examples, ready to paste
 * directly into an LLM chat.
 */
export function formatBriefForLlm(
  brief: PurifiedBrief | null,
  options: FormatBriefOptions = {},
): string {
  if (!brief) return '';

  const viewMode = options.viewMode ?? 'en';
  const translatedBlocks = options.translatedBlocks ?? {};

  const partsWithKeptBlocks = brief.parts.filter((part) =>
    part.items.some((item) => item.kind === 'block'),
  );
  if (partsWithKeptBlocks.length === 0) return '';

  const sections: string[] = [];

  const cleanTitle = brief.title.trim();
  if (brief.year !== null && brief.day !== null) {
    const defaultDayLabel = `day ${brief.day}`;
    const titleSuffix =
      cleanTitle && cleanTitle.toLowerCase() !== defaultDayLabel ? `: ${cleanTitle}` : '';
    sections.push(`# Advent of Code ${brief.year}, Day ${brief.day}${titleSuffix}`);
  } else if (cleanTitle) {
    sections.push(`# ${cleanTitle}`);
  }

  for (const part of partsWithKeptBlocks) {
    const partBlocks: string[] = [];
    const partHeading = viewMode === 'ru' ? `## Часть ${part.part}` : `## Part ${part.part}`;

    for (const item of part.items) {
      if (item.kind !== 'block') continue;
      const blk = item.block;
      const sourceHtml =
        blk.tag === 'pre'
          ? blk.html
          : viewMode === 'ru'
            ? (translatedBlocks[blk.id]?.translatedHtml ?? blk.html)
            : blk.html;

      let md = '';
      if (blk.tag === 'pre') {
        md = wrapFencedCodeBlock(extractPreText(sourceHtml));
      } else if (blk.tag === 'ul' || blk.tag === 'ol') {
        md = htmlListToMarkdown(blk.tag, sourceHtml);
      } else {
        md = htmlParagraphToMarkdown(sourceHtml);
      }

      if (md.length > 0) {
        partBlocks.push(md);
      }
    }

    if (partBlocks.length > 0) {
      sections.push([partHeading, ...partBlocks].join('\n\n'));
    }
  }

  return sections.join('\n\n').trim();
}

/**
 * Copies text to clipboard with an `execCommand('copy')` textarea fallback for restricted
 * Chrome DevTools panel iframes where the async Clipboard API may be blocked by Permissions-Policy.
 */
export async function copyTextToClipboard(text: string): Promise<boolean> {
  if (!text) return false;

  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to legacy textarea copy fallback
  }

  if (typeof document === 'undefined' || !document.body) {
    return false;
  }

  const prevActive = document.activeElement as HTMLElement | null;
  const textarea = document.createElement('textarea');
  textarea.value = text;
  textarea.setAttribute('readonly', '');
  textarea.style.position = 'fixed';
  textarea.style.top = '-9999px';
  textarea.style.left = '-9999px';
  textarea.style.opacity = '0';
  textarea.style.pointerEvents = 'none';
  document.body.appendChild(textarea);

  let ok = false;
  try {
    textarea.focus();
    textarea.select();
    textarea.setSelectionRange(0, text.length);
    ok = typeof document.execCommand === 'function' && document.execCommand('copy');
  } catch {
    ok = false;
  } finally {
    textarea.remove();
    prevActive?.focus?.();
  }

  return ok;
}
