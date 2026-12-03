import type { ArticleBlock, TranslatedBlock, TranslationProgress } from '../domain/schemas';
import type { ITranslator } from '../ports';
import { extractGlossaryHits } from './codeShield';

const PHRASE_TRANSLATIONS: Array<[RegExp, string]> = [
  [/^For example:?$/i, 'Например:'],
  [/^For example,\s*/i, 'Например, '],
  [/^Here are a few more examples:?$/i, 'Ещё несколько примеров:'],
  [/^Here are the other examples:?$/i, 'Остальные примеры:'],
  [/^In the above example,\s*/i, 'В приведённом выше примере '],
  [/^Using the same example as above,\s*/i, 'На том же примере выше '],
  [/^In this example,\s*/i, 'В этом примере '],
  [/^Your puzzle input\b/i, 'Ваши входные данные'],
  [/\bWhat is the\b/gi, 'Чему равно'],
  [/\bHow many\b/gi, 'Сколько'],
];

function applyPhraseHints(html: string): string {
  let out = html;
  for (const [re, ru] of PHRASE_TRANSLATIONS) {
    out = out.replace(re, ru);
  }
  return out;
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
    if (block.tag === 'pre') {
      return {
        blockId: block.id,
        originalHtml: block.html,
        originalText: block.text,
        translatedHtml: block.html,
        translatedText: block.text,
        engine: 'fallback-glossary',
        glossaryHits: [],
      };
    }

    const glossaryHits = extractGlossaryHits(block.text);
    const hintedHtml = applyPhraseHints(block.html);
    const hintedText = applyPhraseHints(block.text);

    return {
      blockId: block.id,
      originalHtml: block.html,
      originalText: block.text,
      translatedHtml: hintedHtml,
      translatedText: hintedText,
      engine: 'fallback-glossary',
      glossaryHits,
    };
  }
}
