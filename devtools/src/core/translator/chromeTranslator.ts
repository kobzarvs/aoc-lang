import type { ArticleBlock, TranslatedBlock, TranslationProgress } from '../domain/schemas';
import type { IStorageVault, ITranslator } from '../ports';
import {
  extractGlossaryHits,
  shieldInlineCode,
  unshieldTranslatedText,
} from './codeShield';
import { FallbackGlossaryTranslator } from './fallbackTranslator';

interface ChromeTranslatorInstance {
  translate(input: string): Promise<string>;
  destroy?: () => void;
}

interface ChromeTranslatorMonitor {
  addEventListener(
    type: 'downloadprogress',
    listener: (event: { loaded?: number; total?: number }) => void,
  ): void;
}

interface ChromeTranslatorStatic {
  availability(opts: {
    sourceLanguage: string;
    targetLanguage: string;
  }): Promise<'available' | 'downloadable' | 'downloading' | 'unavailable'>;
  create(opts: {
    sourceLanguage: string;
    targetLanguage: string;
    monitor?: (m: ChromeTranslatorMonitor) => void;
  }): Promise<ChromeTranslatorInstance>;
}

function getChromeTranslatorApi(): ChromeTranslatorStatic | null {
  const g = globalThis as unknown as { Translator?: ChromeTranslatorStatic };
  if (g.Translator && typeof g.Translator.availability === 'function' && typeof g.Translator.create === 'function') {
    return g.Translator;
  }
  return null;
}

function withTimeout<T>(promise: Promise<T>, ms: number): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = globalThis.setTimeout(() => {
      reject(new Error(`Translator timeout after ${ms}ms`));
    }, ms);
    promise.then(
      (val) => {
        globalThis.clearTimeout(timer);
        resolve(val);
      },
      (err) => {
        globalThis.clearTimeout(timer);
        reject(err);
      },
    );
  });
}

export class ChromeBuiltInTranslator implements ITranslator {
  readonly id = 'chrome-builtin';
  private instance: ChromeTranslatorInstance | null = null;
  private readonly fallback = new FallbackGlossaryTranslator();
  private lastProgress: TranslationProgress = {
    availability: 'fallback',
    downloadPercent: null,
    engineLabel: 'Офлайн-глоссарий (EN + RU)',
  };

  constructor(private readonly vault: IStorageVault) {}

  async getProgress(): Promise<TranslationProgress> {
    const api = getChromeTranslatorApi();
    if (!api) {
      this.lastProgress = {
        availability: 'fallback',
        downloadPercent: null,
        engineLabel: 'Офлайн-разбор (Chrome Translator недоступен)',
      };
      return this.lastProgress;
    }

    try {
      const avail = await withTimeout(
        api.availability({ sourceLanguage: 'en', targetLanguage: 'ru' }),
        600,
      );
      if (avail === 'available') {
        this.lastProgress = {
          availability: 'ready',
          downloadPercent: 100,
          engineLabel: 'Chrome TranslateKit (локально EN → RU)',
        };
      } else if (avail === 'downloadable') {
        this.lastProgress = {
          availability: 'downloadable',
          downloadPercent: 0,
          engineLabel: 'Chrome TranslateKit (пакет EN → RU готов к загрузке)',
        };
      } else if (avail === 'downloading') {
        this.lastProgress = {
          availability: 'downloading',
          downloadPercent: this.lastProgress.downloadPercent ?? 10,
          engineLabel: 'Загрузка языкового пакета EN → RU…',
        };
      } else {
        this.lastProgress = {
          availability: 'fallback',
          downloadPercent: null,
          engineLabel: 'Офлайн-глоссарий (пакет EN → RU не поддерживается)',
        };
      }
      return this.lastProgress;
    } catch {
      this.lastProgress = {
        availability: 'fallback',
        downloadPercent: null,
        engineLabel: 'Офлайн-глоссарий (EN + RU)',
      };
      return this.lastProgress;
    }
  }

  async ensureReady(
    onProgress?: (progress: TranslationProgress) => void,
  ): Promise<TranslationProgress> {
    if (this.instance) {
      return this.lastProgress;
    }
    const api = getChromeTranslatorApi();
    if (!api) {
      const p = await this.getProgress();
      onProgress?.(p);
      return p;
    }

    try {
      const avail = await withTimeout(
        api.availability({ sourceLanguage: 'en', targetLanguage: 'ru' }),
        600,
      );
      if (avail === 'unavailable') {
        const p = await this.getProgress();
        onProgress?.(p);
        return p;
      }

      this.instance = await api.create({
        sourceLanguage: 'en',
        targetLanguage: 'ru',
        monitor: (monitor) => {
          monitor.addEventListener('downloadprogress', (evt) => {
            const pct =
              typeof evt.loaded === 'number'
                ? Math.round((evt.loaded <= 1 ? evt.loaded * 100 : evt.loaded))
                : null;
            this.lastProgress = {
              availability: 'downloading',
              downloadPercent: pct,
              engineLabel:
                pct !== null
                  ? `Загрузка Chrome TranslateKit: ${pct}%`
                  : 'Загрузка Chrome TranslateKit…',
            };
            onProgress?.(this.lastProgress);
          });
        },
      });

      this.lastProgress = {
        availability: 'ready',
        downloadPercent: 100,
        engineLabel: 'Chrome TranslateKit (локально EN → RU)',
      };
      onProgress?.(this.lastProgress);
      return this.lastProgress;
    } catch {
      this.instance = null;
      this.lastProgress = {
        availability: 'fallback',
        downloadPercent: null,
        engineLabel: 'Офлайн-глоссарий (EN + RU)',
      };
      onProgress?.(this.lastProgress);
      return this.lastProgress;
    }
  }

  async translateBlock(block: ArticleBlock, cacheKey: string): Promise<TranslatedBlock> {
    // Code blocks (<pre>) are never machine-translated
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

    const cache = (await this.vault.get('translationCache')) ?? {};
    const cached = cache[cacheKey];
    if (cached && cached.engine === 'chrome-builtin') {
      return cached;
    }

    if (!this.instance) {
      const status = await this.getProgress();
      if (status.availability === 'ready') {
        await this.ensureReady();
      }
    }

    if (!this.instance) {
      return this.fallback.translateBlock(block, cacheKey);
    }

    try {
      const glossaryHits = extractGlossaryHits(block.text);
      if (block.tag === 'ul' || block.tag === 'ol') {
        const parser = new DOMParser();
        const doc = parser.parseFromString(`<${block.tag}>${block.html}</${block.tag}>`, 'text/html');
        const listEl = doc.body.firstElementChild;
        const items = listEl ? Array.from(listEl.querySelectorAll('li')) : [];
        const translatedLis: string[] = [];
        const translatedTexts: string[] = [];

        for (const li of items) {
          const { maskedText, codeTokens } = shieldInlineCode(li.innerHTML);
          const rawRu = await this.instance.translate(maskedText);
          const restored = unshieldTranslatedText(rawRu, codeTokens);
          translatedLis.push(`<li>${restored.html}</li>`);
          translatedTexts.push(`• ${restored.text}`);
        }

        const result: TranslatedBlock = {
          blockId: block.id,
          originalHtml: block.html,
          originalText: block.text,
          translatedHtml: translatedLis.join(''),
          translatedText: translatedTexts.join('\n'),
          engine: 'chrome-builtin',
          glossaryHits,
        };
        await this.persistCache(cacheKey, result);
        return result;
      }

      const { maskedText, codeTokens } = shieldInlineCode(block.html);
      const rawRu = await this.instance.translate(maskedText);
      const restored = unshieldTranslatedText(rawRu, codeTokens);
      const result: TranslatedBlock = {
        blockId: block.id,
        originalHtml: block.html,
        originalText: block.text,
        translatedHtml: restored.html,
        translatedText: restored.text,
        engine: 'chrome-builtin',
        glossaryHits,
      };
      await this.persistCache(cacheKey, result);
      return result;
    } catch {
      return this.fallback.translateBlock(block, cacheKey);
    }
  }

  private async persistCache(cacheKey: string, item: TranslatedBlock): Promise<void> {
    try {
      const prev = (await this.vault.get('translationCache')) ?? {};
      const keys = Object.keys(prev);
      const trimmed: Record<string, TranslatedBlock> = {};
      // Keep cache bounded at 250 entries
      for (const k of keys.slice(-249)) {
        const val = prev[k];
        if (val) trimmed[k] = val;
      }
      trimmed[cacheKey] = item;
      await this.vault.set('translationCache', trimmed);
    } catch {
      // Ignore storage quota errors cleanly
    }
  }
}
