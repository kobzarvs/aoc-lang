import { afterEach, describe, expect, it, vi } from 'vitest';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import type { ArticleBlock } from '@/core/domain/schemas';
import { ChromeBuiltInTranslator } from '@/core/translator/chromeTranslator';
import { shieldInlineCode, unshieldTranslatedText } from '@/core/translator/codeShield';

describe('Code Shield & ChromeBuiltInTranslator', () => {
  afterEach(() => {
    delete (globalThis as Record<string, unknown>).Translator;
  });

  it('protects inline <code> and <em><code> tokens verbatim across machine translation', () => {
    const html =
      'Find all squares formed by <code>#</code> tiles; in this example the total is <em><code>186276</code></em>.';
    const shielded = shieldInlineCode(html);
    expect(shielded.codeTokens).toHaveLength(2);
    expect(shielded.maskedText).toContain(shielded.codeTokens[0]!.placeholder);
    expect(shielded.maskedText).toContain(shielded.codeTokens[1]!.placeholder);

    // Simulate translator adding spaces around placeholder and using clumsy phrasing
    const tag = shielded.tokenTag ?? 'AOCCODE';
    const fakeRu = `Найдите все квадраты из [[ ${tag}_0 ]] клеток; ваш ввод головоломки даёт [[ ${tag}_1 ]].`;
    const restored = unshieldTranslatedText(fakeRu, shielded.codeTokens, shielded.tokenTag);
    expect(restored.html).toContain('<code>#</code>');
    expect(restored.html).toContain('<em><code>186276</code></em>');
    expect(restored.html).toContain('ваши входные данные');
  });

  it('uses Chrome Built-in Translator when available and caches translated blocks in IStorageVault', async () => {
    const translateSpy = vi.fn(async (input: string) => `ПЕРЕВОД: ${input}`);
    (globalThis as Record<string, unknown>).Translator = {
      availability: vi.fn(async () => 'available'),
      create: vi.fn(async () => ({ translate: translateSpy })),
    };

    const vault = new InMemoryStorageVault();
    const tr = new ChromeBuiltInTranslator(vault);
    const block: ArticleBlock = {
      id: 'p1-b2',
      idx: 2,
      tag: 'p',
      html: 'Your puzzle input is a grid of <code>#</code> symbols.',
      text: 'Your puzzle input is a grid of # symbols.',
      role: 'input-anchor',
      keep: true,
      easterEggs: [],
    };

    const first = await tr.translateBlock(block, 'cache-key-1');
    expect(first.engine).toBe('chrome-builtin');
    expect(first.translatedHtml).toContain('ПЕРЕВОД:');
    expect(first.translatedHtml).toContain('<code>#</code>');
    expect(translateSpy).toHaveBeenCalledTimes(1);

    // Second call hits cache without invoking Translator.translate again
    const second = await tr.translateBlock(block, 'cache-key-1');
    expect(second.translatedHtml).toBe(first.translatedHtml);
    expect(translateSpy).toHaveBeenCalledTimes(1);
  });

  it('falls back gracefully when Chrome Built-in Translator is unavailable', async () => {
    const vault = new InMemoryStorageVault();
    const tr = new ChromeBuiltInTranslator(vault);
    const progress = await tr.getProgress();
    expect(progress.availability).toBe('fallback');

    const block: ArticleBlock = {
      id: 'p1-b1',
      idx: 1,
      tag: 'p',
      html: 'For example, count orthogonally adjacent tiles on the grid.',
      text: 'For example, count orthogonally adjacent tiles on the grid.',
      role: 'rule',
      keep: true,
      easterEggs: [],
    };

    const res = await tr.translateBlock(block, 'cache-key-fallback');
    expect(res.engine).toBe('fallback-glossary');
    expect(res.translatedText).toContain('Например,');
    expect(res.glossaryHits.some((g) => g.en === 'grid')).toBe(true);
  });
});
