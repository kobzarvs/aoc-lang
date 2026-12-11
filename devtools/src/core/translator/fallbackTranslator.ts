import type { ArticleBlock, TranslatedBlock, TranslationProgress } from '../domain/schemas';
import { sanitizePuzzleHtml } from '../extractor/htmlSanitizer';
import type { ITranslator } from '../ports';
import { extractGlossaryHits } from './codeShield';

const LEADING_PHRASE_TRANSLATIONS: Array<[RegExp, string]> = [
  [/^(\s*)For example:?$/i, '$1Например:'],
  [/^(\s*)For example,\s*/i, '$1Например, '],
  [/^(\s*)Here are a few more examples:?$/i, '$1Ещё несколько примеров:'],
  [/^(\s*)Here are the other examples:?$/i, '$1Остальные примеры:'],
  [/^(\s*)In the above example,\s*/i, '$1В приведённом выше примере '],
  [/^(\s*)Using the same example as above,\s*/i, '$1На том же примере выше '],
  [/^(\s*)In this example,\s*/i, '$1В этом примере '],
  [/^(\s*)Your puzzle input\b/i, '$1Ваши входные данные'],
];

const INLINE_PHRASE_TRANSLATIONS: Array<[RegExp, string]> = [
  [/\bWhat is the\b/gi, 'Чему равно'],
  [/\bHow many\b/gi, 'Сколько'],
];

function applyPhraseHintsToText(text: string, allowLeading: boolean): string {
  let out = text;
  if (allowLeading) {
    for (const [re, ru] of LEADING_PHRASE_TRANSLATIONS) {
      out = out.replace(re, ru);
    }
  }
  for (const [re, ru] of INLINE_PHRASE_TRANSLATIONS) {
    out = out.replace(re, ru);
  }
  return out;
}

/**
 * Applies offline Russian phrase hints ONLY to text nodes outside `<code>` / `<pre>` and never
 * touches HTML tags or attributes (NEW-D4, Б13).
 */
function applyShieldedPhraseHintsHtml(sanitizedHtml: string): string {
  const parser = new DOMParser();
  const doc = parser.parseFromString(`<div id="fb-root">${sanitizedHtml}</div>`, 'text/html');
  const root = doc.getElementById('fb-root');
  if (!root) return sanitizedHtml;

  const walk = (node: Node, state: { seenNonEmptyText: boolean }): void => {
    if (node.nodeType === 3) {
      const raw = node.textContent ?? '';
      if (raw.trim().length > 0) {
        const allowLeading = !state.seenNonEmptyText;
        state.seenNonEmptyText = true;
        node.textContent = applyPhraseHintsToText(raw, allowLeading);
      }
      return;
    }
    if (node.nodeType !== 1) return;
    const el = node as Element;
    const tag = el.tagName.toLowerCase();
    // Shield inline code and preformatted text verbatim
    if (tag === 'code' || tag === 'pre' || tag === 'kbd' || tag === 'var') {
      state.seenNonEmptyText = true;
      return;
    }
    // Each list item starts its own leading-phrase scope
    const childState = tag === 'li' ? { seenNonEmptyText: false } : state;
    for (const child of Array.from(el.childNodes)) {
      walk(child, childState);
    }
  };

  walk(root, { seenNonEmptyText: false });
  return sanitizePuzzleHtml(root.innerHTML);
}

export class FallbackGlossaryTranslator implements ITranslator {
  readonly id = 'fallback-glossary';

  async getProgress(): Promise<TranslationProgress> {
    return {
      availability: 'fallback',
      downloadPercent: null,
      engineLabel: 'Офлайн-очистка + глоссарий AoC',
    };
  }

  async ensureReady(): Promise<TranslationProgress> {
    return this.getProgress();
  }

  async translateBlock(block: ArticleBlock, _cacheKey: string): Promise<TranslatedBlock> {
    const safeHtml = sanitizePuzzleHtml(block.html, {
      stripOuterCode: block.tag === 'pre',
    });

    if (block.tag === 'pre') {
      return {
        blockId: block.id,
        originalHtml: safeHtml,
        originalText: block.text,
        translatedHtml: safeHtml,
        translatedText: block.text,
        engine: 'fallback-glossary',
        glossaryHits: [],
      };
    }

    const glossaryHits = extractGlossaryHits(block.text);
    const hintedHtml = applyShieldedPhraseHintsHtml(safeHtml);
    const hintedText = applyPhraseHintsToText(block.text, true);

    return {
      blockId: block.id,
      originalHtml: safeHtml,
      originalText: block.text,
      translatedHtml: hintedHtml,
      translatedText: hintedText,
      engine: 'fallback-glossary',
      glossaryHits,
    };
  }
}
