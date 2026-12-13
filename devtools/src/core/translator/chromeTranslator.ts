import type {
  ArticleBlock,
  CachedTranslationEntry,
  TranslatedBlock,
  TranslationProgress,
} from '../domain/schemas';
import { sanitizePuzzleHtml } from '../extractor/htmlSanitizer';
import type { IStorageVault, ITranslator } from '../ports';
import {
  applyRuPostFixes,
  escapeHtml,
  extractGlossaryHits,
  hasLeakedPlaceholder,
  type InlineSegment,
  shieldInlineCode,
  splitSegmentBoundaries,
  unshieldTranslatedText,
} from './codeShield';
import { FallbackGlossaryTranslator } from './fallbackTranslator';

const MAX_CACHE_ENTRIES = 150;
const MAX_CACHE_BYTES = 512 * 1024;
const CREATE_TIMEOUT_MS = 10_000;
const TRANSLATE_TIMEOUT_MS = 8_000;
const textEncoder = new TextEncoder();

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
  if (
    g.Translator &&
    typeof g.Translator.availability === 'function' &&
    typeof g.Translator.create === 'function'
  ) {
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

function toCompactCacheEntry(item: TranslatedBlock): CachedTranslationEntry {
  return {
    blockId: item.blockId,
    translatedHtml: item.translatedHtml,
    translatedText: item.translatedText,
    engine: item.engine,
    glossaryHits: item.glossaryHits,
  };
}

function trimTranslationCache(
  entries: Record<string, CachedTranslationEntry>,
): Record<string, CachedTranslationEntry> {
  const orderedKeys = Object.keys(entries).slice(-MAX_CACHE_ENTRIES);
  const trimmed: Record<string, CachedTranslationEntry> = {};
  for (const k of orderedKeys) {
    const val = entries[k];
    if (val) {
      // Strip legacy duplicate originalHtml/originalText if present
      trimmed[k] = {
        blockId: val.blockId,
        translatedHtml: val.translatedHtml,
        translatedText: val.translatedText,
        engine: val.engine,
        glossaryHits: val.glossaryHits ?? [],
      };
    }
  }

  let keys = Object.keys(trimmed);
  while (keys.length > 0 && textEncoder.encode(JSON.stringify(trimmed)).byteLength > MAX_CACHE_BYTES) {
    const oldest = keys.shift();
    if (oldest) delete trimmed[oldest];
  }
  return trimmed;
}

export class ChromeBuiltInTranslator implements ITranslator {
  readonly id = 'chrome-builtin';
  private instance: ChromeTranslatorInstance | null = null;
  private readyPromise: Promise<TranslationProgress> | null = null;
  private pendingCacheWrites: Record<string, CachedTranslationEntry> = {};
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
    if (this.readyPromise) {
      return this.readyPromise;
    }

    this.readyPromise = (async () => {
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

        let settled = false;
        const createPromise = api.create({
          sourceLanguage: 'en',
          targetLanguage: 'ru',
          monitor: (monitor) => {
            monitor.addEventListener('downloadprogress', (evt) => {
              if (settled) return;
              const pct =
                typeof evt.loaded === 'number'
                  ? Math.round(evt.loaded <= 1 ? evt.loaded * 100 : evt.loaded)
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
        void createPromise.then(
          (lateInstance) => {
            if (settled && lateInstance !== this.instance) {
              try {
                lateInstance?.destroy?.();
              } catch {
                // Ignore cleanup errors on late-created translator instances
              }
            }
          },
          () => undefined,
        );
        try {
          this.instance = await withTimeout(createPromise, CREATE_TIMEOUT_MS);
        } finally {
          settled = true;
        }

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
      } finally {
        if (!this.instance) {
          this.readyPromise = null;
        }
      }
    })();

    return this.readyPromise;
  }

  private async translateSegmentsIndividually(
    segments: InlineSegment[],
    deadlineMs: number,
  ): Promise<{ html: string; text: string }> {
    const htmlParts: string[] = [];
    const textParts: string[] = [];

    for (let segIdx = 0; segIdx < segments.length; segIdx += 1) {
      const seg = segments[segIdx]!;
      if (seg.kind === 'token') {
        htmlParts.push(sanitizePuzzleHtml(seg.html));
        textParts.push(seg.text);
        continue;
      }

      const { prefix, core, suffix } = splitSegmentBoundaries(seg.text);
      if (!/[a-zA-Z]/.test(core)) {
        htmlParts.push(escapeHtml(seg.text));
        textParts.push(seg.text);
        continue;
      }

      const remaining = deadlineMs - Date.now();
      if (remaining <= 0) {
        throw new Error(`Translator timeout after ${TRANSLATE_TIMEOUT_MS}ms`);
      }

      const rawRu = await withTimeout(this.instance!.translate(core), remaining);
      let polishedCore = applyRuPostFixes(rawRu.trim());
      if (polishedCore.length === 0) {
        polishedCore = core;
      }

      const startsLower = /^[a-z]/.test(core);
      const endsSentenceBefore = /[.!?]\s*$/.test(prefix);
      if (
        startsLower &&
        segIdx > 0 &&
        !endsSentenceBefore &&
        /^[А-ЯЁ](?:$|[а-яё]|\s+[а-яё])/.test(polishedCore)
      ) {
        polishedCore = polishedCore[0]!.toLowerCase() + polishedCore.slice(1);
      }

      const combined = `${prefix}${polishedCore}${suffix}`;
      htmlParts.push(escapeHtml(combined));
      textParts.push(combined);
    }

    return {
      html: htmlParts.join(''),
      text: textParts.join(''),
    };
  }

  private async translateInlineHtml(
    sanitizedHtml: string,
  ): Promise<{ html: string; text: string }> {
    const { maskedText, codeTokens, tokenTag, segments, hasTranslatableText } =
      shieldInlineCode(sanitizedHtml);
    if (maskedText.length === 0) {
      return { html: '', text: '' };
    }

    // Pure-code or non-alphabetic inline block — preserve verbatim without invoking NMT.
    if (!hasTranslatableText && segments) {
      const htmlParts: string[] = [];
      const textParts: string[] = [];
      for (const seg of segments) {
        if (seg.kind === 'token') {
          htmlParts.push(sanitizePuzzleHtml(seg.html));
          textParts.push(seg.text);
        } else {
          htmlParts.push(escapeHtml(seg.text));
          textParts.push(seg.text);
        }
      }
      return { html: htmlParts.join(''), text: textParts.join('') };
    }

    const deadlineMs = Date.now() + TRANSLATE_TIMEOUT_MS;
    const rawRu = await withTimeout(
      this.instance!.translate(maskedText),
      TRANSLATE_TIMEOUT_MS,
    );
    const restored = unshieldTranslatedText(rawRu, codeTokens, tokenTag);

    if (restored.intact || codeTokens.length === 0 || !segments) {
      return { html: restored.html, text: restored.text };
    }

    // Automatic DOM-segment recovery: when NMT drops, duplicates, or corrupts a placeholder,
    // translate only the prose spans between shielded DOM nodes so no placeholder can ever leak.
    return this.translateSegmentsIndividually(segments, deadlineMs);
  }

  private async translateListElement(
    listEl: Element,
    depth = 0,
  ): Promise<{ html: string; text: string }> {
    const directItems = Array.from(listEl.children).filter(
      (child) => child.tagName.toLowerCase() === 'li',
    );
    const translatedLis: string[] = [];
    const translatedTexts: string[] = [];
    const indent = '  '.repeat(depth);

    for (const li of directItems) {
      const inlineClone = li.cloneNode(true) as Element;
      // Н-29: preserve both nested lists AND `<pre>` code blocks untouched (never machine-translated)
      const extractedChildren: Array<
        | { kind: 'list'; el: Element }
        | { kind: 'pre'; html: string; text: string }
      > = [];
      for (const child of Array.from(inlineClone.children)) {
        const tag = child.tagName.toLowerCase();
        if (tag === 'ul' || tag === 'ol') {
          extractedChildren.push({ kind: 'list', el: child });
          child.remove();
        } else if (tag === 'pre') {
          extractedChildren.push({
            kind: 'pre',
            html: sanitizePuzzleHtml(child.outerHTML),
            text: child.textContent ?? '',
          });
          child.remove();
        }
      }

      let restoredHtml = '';
      let restoredText = '';
      const inlineHtml = inlineClone.innerHTML.trim();
      if (inlineHtml.length > 0) {
        const restored = await this.translateInlineHtml(inlineHtml);
        restoredHtml = restored.html;
        restoredText = restored.text;
      }

      const nestedHtmlParts: string[] = [];
      const nestedTextParts: string[] = [];
      for (const child of extractedChildren) {
        if (child.kind === 'pre') {
          nestedHtmlParts.push(child.html);
          if (child.text) nestedTextParts.push(child.text);
        } else {
          const nestedTag = child.el.tagName.toLowerCase() === 'ol' ? 'ol' : 'ul';
          const sub = await this.translateListElement(child.el, depth + 1);
          nestedHtmlParts.push(`<${nestedTag}>${sub.html}</${nestedTag}>`);
          if (sub.text) nestedTextParts.push(sub.text);
        }
      }

      translatedLis.push(`<li>${restoredHtml}${nestedHtmlParts.join('')}</li>`);
      if (restoredText) {
        translatedTexts.push(`${indent}• ${restoredText}`);
      }
      if (nestedTextParts.length > 0) {
        translatedTexts.push(nestedTextParts.join('\n'));
      }
    }

    return {
      html: translatedLis.join(''),
      text: translatedTexts.join('\n'),
    };
  }

  async translateBlock(
    block: ArticleBlock,
    cacheKey: string,
    options?: { deferCacheWrite?: boolean },
  ): Promise<TranslatedBlock> {
    const safeOrigHtml = sanitizePuzzleHtml(block.html, {
      stripOuterCode: block.tag === 'pre',
    });

    // Code blocks (<pre>) are never machine-translated
    if (block.tag === 'pre') {
      return {
        blockId: block.id,
        originalHtml: safeOrigHtml,
        originalText: block.text,
        translatedHtml: safeOrigHtml,
        translatedText: block.text,
        engine: 'fallback-glossary',
        glossaryHits: [],
      };
    }

    const pendingHit = this.pendingCacheWrites[cacheKey];
    if (
      pendingHit &&
      pendingHit.engine === 'chrome-builtin' &&
      !hasLeakedPlaceholder(pendingHit.translatedHtml, safeOrigHtml) &&
      !hasLeakedPlaceholder(pendingHit.translatedText, safeOrigHtml)
    ) {
      return {
        blockId: block.id,
        originalHtml: safeOrigHtml,
        originalText: block.text,
        translatedHtml: sanitizePuzzleHtml(pendingHit.translatedHtml),
        translatedText: pendingHit.translatedText,
        engine: pendingHit.engine,
        glossaryHits: pendingHit.glossaryHits ?? [],
      };
    }

    let cached: CachedTranslationEntry | undefined;
    try {
      const cache = (await this.vault.get('translationCache')) ?? {};
      cached = cache[cacheKey];
    } catch {
      cached = undefined;
    }

    if (
      cached &&
      cached.engine === 'chrome-builtin' &&
      !hasLeakedPlaceholder(cached.translatedHtml, safeOrigHtml) &&
      !hasLeakedPlaceholder(cached.translatedText, safeOrigHtml)
    ) {
      return {
        blockId: block.id,
        originalHtml: safeOrigHtml,
        originalText: block.text,
        translatedHtml: sanitizePuzzleHtml(cached.translatedHtml),
        translatedText: cached.translatedText,
        engine: cached.engine,
        glossaryHits: cached.glossaryHits ?? [],
      };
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
      let result: TranslatedBlock;

      if (block.tag === 'ul' || block.tag === 'ol') {
        const parser = new DOMParser();
        const doc = parser.parseFromString(
          `<${block.tag}>${safeOrigHtml}</${block.tag}>`,
          'text/html',
        );
        const listEl = doc.body.firstElementChild;
        const translated = listEl
          ? await this.translateListElement(listEl, 0)
          : { html: '', text: '' };

        result = {
          blockId: block.id,
          originalHtml: safeOrigHtml,
          originalText: block.text,
          translatedHtml: sanitizePuzzleHtml(translated.html),
          translatedText: translated.text,
          engine: 'chrome-builtin',
          glossaryHits,
        };
      } else {
        const restored = await this.translateInlineHtml(safeOrigHtml);
        result = {
          blockId: block.id,
          originalHtml: safeOrigHtml,
          originalText: block.text,
          translatedHtml: sanitizePuzzleHtml(restored.html),
          translatedText: restored.text,
          engine: 'chrome-builtin',
          glossaryHits,
        };
      }

      this.pendingCacheWrites[cacheKey] = toCompactCacheEntry(result);
      if (!options?.deferCacheWrite) {
        await this.flushCache();
      }
      return result;
    } catch {
      return this.fallback.translateBlock(block, cacheKey);
    }
  }

  async flushCache(): Promise<void> {
    const batch = { ...this.pendingCacheWrites };
    const batchKeys = Object.keys(batch);
    if (batchKeys.length === 0) return;

    try {
      const prev = (await this.vault.get('translationCache')) ?? {};
      const merged: Record<string, CachedTranslationEntry> = { ...prev, ...batch };
      const trimmed = trimTranslationCache(merged);
      await this.vault.set('translationCache', trimmed);
      // Н-34: clear only after vault.set succeeds, preserving entries updated concurrently
      for (const key of batchKeys) {
        if (this.pendingCacheWrites[key] === batch[key]) {
          delete this.pendingCacheWrites[key];
        }
      }
    } catch {
      // Retain pendingCacheWrites so transient storage failures are not lost
    }
  }
}
