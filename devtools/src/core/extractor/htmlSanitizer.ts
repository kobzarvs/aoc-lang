const ALLOWED_TAGS = new Set([
  'code',
  'em',
  'strong',
  'b',
  'i',
  'u',
  's',
  'span',
  'a',
  'ul',
  'ol',
  'li',
  'br',
  'p',
  'pre',
  'sup',
  'sub',
  'kbd',
  'var',
]);

const DROPPED_TAGS = new Set([
  'script',
  'style',
  'iframe',
  'object',
  'embed',
  'svg',
  'math',
  'form',
  'input',
  'button',
  'textarea',
  'select',
  'img',
  'video',
  'audio',
  'source',
  'picture',
  'link',
  'meta',
  'base',
  'noscript',
  'template',
  'head',
  'title',
]);

const DEFAULT_BASE_URL = 'https://adventofcode.com/';

function escapeText(raw: string): string {
  return raw.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

function escapeAttr(raw: string): string {
  return escapeText(raw).replace(/"/g, '&quot;');
}

function resolveSafeHttpUrl(rawHref: string, baseUrl: string): string | null {
  const trimmed = rawHref.trim();
  if (!trimmed) return null;
  // Strip ASCII control chars that browsers might ignore when sniffing schemes like `java\tscript:`
  const cleaned = trimmed.replace(/[\u0000-\u001f\u007f]+/g, '');
  if (!cleaned) return null;
  try {
    const resolved = new URL(cleaned, baseUrl);
    if (resolved.protocol !== 'https:' && resolved.protocol !== 'http:') {
      return null;
    }
    return resolved.toString();
  } catch {
    return null;
  }
}

function getNonWhitespaceChildren(el: Element): ChildNode[] {
  return Array.from(el.childNodes).filter(
    (node) => !(node.nodeType === 3 && (node.textContent?.trim() ?? '') === ''),
  );
}

/**
 * Pure allowlist HTML sanitizer for Advent of Code puzzle prose and cached translations (Б13, NEW-D5).
 * - Strips scripts, event handlers, styles, iframes, images, forms, and all non-allowlisted attributes.
 * - Resolves `<a href>` against `adventofcode.com`, allowing only `http:`/`https:`, and enforces
 *   `target="_blank" rel="noopener noreferrer"` so links never navigate the extension panel iframe.
 * - Optionally unwraps a sole outer `<code>` wrapper inside `<pre>` blocks.
 */
export function sanitizePuzzleHtml(
  html: string,
  opts?: { stripOuterCode?: boolean; baseUrl?: string },
): string {
  if (!html) return '';

  const baseUrl = opts?.baseUrl || DEFAULT_BASE_URL;
  const parser = new DOMParser();
  const doc = parser.parseFromString(`<div id="aoc-sanitize-root">${html}</div>`, 'text/html');
  const root = doc.getElementById('aoc-sanitize-root');
  if (!root) return escapeText(html);

  const serializeChildren = (parent: Element): string => {
    let out = '';
    for (const child of Array.from(parent.childNodes)) {
      out += serializeNode(child);
    }
    return out;
  };

  const serializeNode = (node: Node): string => {
    if (node.nodeType === 3) {
      return escapeText(node.textContent ?? '');
    }
    if (node.nodeType !== 1) {
      return '';
    }
    const el = node as Element;
    const tag = el.tagName.toLowerCase();

    if (DROPPED_TAGS.has(tag)) {
      return '';
    }

    if (!ALLOWED_TAGS.has(tag)) {
      return serializeChildren(el);
    }

    if (tag === 'br') {
      return '<br>';
    }

    const inner = serializeChildren(el);

    if (tag === 'a') {
      const rawHref = el.getAttribute('href') ?? '';
      const safeHref = resolveSafeHttpUrl(rawHref, baseUrl);
      if (!safeHref) {
        return inner;
      }
      return `<a href="${escapeAttr(safeHref)}" target="_blank" rel="noopener noreferrer">${inner}</a>`;
    }

    if (tag === 'span') {
      const title = el.getAttribute('title');
      if (title !== null && title.trim().length > 0) {
        return `<span title="${escapeAttr(title)}">${inner}</span>`;
      }
      return `<span>${inner}</span>`;
    }

    return `<${tag}>${inner}</${tag}>`;
  };

  if (opts?.stripOuterCode) {
    const nonWs = getNonWhitespaceChildren(root);
    if (
      nonWs.length === 1 &&
      nonWs[0]?.nodeType === 1 &&
      (nonWs[0] as Element).tagName.toLowerCase() === 'code'
    ) {
      return serializeChildren(nonWs[0] as Element);
    }
  }

  return serializeChildren(root);
}
