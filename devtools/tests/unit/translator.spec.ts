import { afterEach, describe, expect, it, vi } from 'vitest';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import type { ArticleBlock } from '@/core/domain/schemas';
import { ChromeBuiltInTranslator } from '@/core/translator/chromeTranslator';
import {
  hasLeakedPlaceholder,
  shieldInlineCode,
  splitSegmentBoundaries,
  unshieldTranslatedText,
} from '@/core/translator/codeShield';

describe('Code Shield & ChromeBuiltInTranslator', () => {
  afterEach(() => {
    delete (globalThis as Record<string, unknown>).Translator;
  });

  it('protects inline <code>, <em><code>, and numeric <em> tokens with bracket-free placeholders', () => {
    const html =
      'Find all squares formed by <code>#</code> tiles; there are <em>123</em> robots, and in this example the total is <em><code>186276</code></em> (not <em>zero</em>).';
    const shielded = shieldInlineCode(html);
    expect(shielded.codeTokens).toHaveLength(3);
    // Placeholders must NOT use brackets so TranslateKit never strips/mismatches `[` / `]`
    for (const tok of shielded.codeTokens) {
      expect(tok.placeholder).not.toMatch(/[\[\]{}<>_]/);
      expect(shielded.maskedText).toContain(tok.placeholder);
    }
    // Prose <em> remains translatable instead of being frozen in English
    expect(shielded.maskedText).toContain('(not zero)');

    // Simulate translator adding spaces/hyphens/lowercase around placeholders and clumsy phrasing
    const tag = shielded.tokenTag ?? 'QZV';
    const fakeRu = `Найдите все квадраты из ${tag.toLowerCase()} 0 w клеток; всего ${tag}-1-W роботов; ваш ввод головоломки даёт ${tag}2W (не ноль).`;
    const restored = unshieldTranslatedText(fakeRu, shielded.codeTokens, shielded.tokenTag);
    expect(restored.intact).toBe(true);
    expect(restored.html).toContain('<code>#</code>');
    expect(restored.html).toContain('<em>123</em>');
    expect(restored.html).toContain('<em><code>186276</code></em>');
    expect(restored.html).toContain('ваши входные данные');
  });

  it('handles adjacent digits, plural suffixes, literal brackets, <br>, and dropped suffix safely', () => {
    const html =
      'List [<code>1</code>, <code>2</code>], <code>#</code>s, <code>1</code>0, <code>2</code>way, <code>a</code><code>b</code>.<br>Next line.';
    const shielded = shieldInlineCode(html);
    expect(shielded.codeTokens).toHaveLength(7);
    expect(shielded.maskedText).toContain('Next line.');
    expect(shielded.maskedText).not.toContain('.Next');

    const restored = unshieldTranslatedText(
      shielded.maskedText,
      shielded.codeTokens,
      shielded.tokenTag,
    );
    expect(restored.intact).toBe(true);
    expect(restored.html).toContain('[<code>1</code>, <code>2</code>]');
    expect(restored.html).toContain('<code>#</code>s');
    expect(restored.html).toContain('<code>1</code>0');
    expect(restored.html).toContain('<code>2</code>way');
    expect(restored.html).toContain('<code>a</code><code>b</code>');
    expect(restored.html).toContain('. Next line.');

    // Dropping trailing suffix `W` before English word `with` must not consume the `w` of `with`
    const oneTok = shieldInlineCode('Move <code>1</code> with care.');
    const droppedSuffix = unshieldTranslatedText(
      `Переместите ${oneTok.tokenTag}0 with осторожностью.`,
      oneTok.codeTokens,
      oneTok.tokenTag,
    );
    expect(droppedSuffix.intact).toBe(true);
    expect(droppedSuffix.html).toBe('Переместите <code>1</code> with осторожностью.');

    // Legacy bracketed tokens with dropped/asymmetric brackets (`[AOCCODE_0]`, `[AOCCODE_1]]`)
    const legacyTokens = [
      { placeholder: '[[AOCCODE_0]]', html: '<code>.</code>', text: '.' },
      { placeholder: '[[AOCCODE_1]]', html: '<code>#</code>', text: '#' },
      { placeholder: '[[AOCCODE_2]]', html: '<code>@</code>', text: '@' },
      { placeholder: '[[AOCCODE_3]]', html: '<code>S</code>', text: 'S' },
    ];
    const legacyRestored = unshieldTranslatedText(
      'Каждая область состоит из путей ([AOCCODE_0]), кристаллов ([AOCCODE_1]]), роботов ([AOCCODE_2]]) и укрытий ([[AOCCODE_3]]).',
      legacyTokens,
      'AOCCODE',
    );
    expect(legacyRestored.intact).toBe(true);
    expect(legacyRestored.html).toBe(
      'Каждая область состоит из путей (<code>.</code>), кристаллов (<code>#</code>), роботов (<code>@</code>) и укрытий (<code>S</code>).',
    );
  });

  it('detects dropped, duplicated, out-of-range, or mangled placeholders as not intact', () => {
    const html = 'Paths (<code>.</code>) and crystals (<code>#</code>).';
    const { codeTokens, tokenTag } = shieldInlineCode(html);
    const tag = tokenTag ?? 'QZV';

    expect(unshieldTranslatedText(`Пути (${tag}0W) и кристаллы ().`, codeTokens, tag).intact).toBe(
      false,
    );
    expect(
      unshieldTranslatedText(`Пути (${tag}0W) и кристаллы (${tag}0W).`, codeTokens, tag).intact,
    ).toBe(false);
    expect(
      unshieldTranslatedText(`Пути (${tag}0W) и кристаллы (${tag}9W).`, codeTokens, tag).intact,
    ).toBe(false);
    expect(
      unshieldTranslatedText(`Пути (${tag}0W) и кристаллы (${tag}OW).`, codeTokens, tag).intact,
    ).toBe(false);
    expect(
      unshieldTranslatedText(`Пути (${tag}0W) и кристаллы (${tag}00W).`, codeTokens, tag).intact,
    ).toBe(false);
  });

  it('avoids collisions when literal QZV sentinel appears in prose or inline code', () => {
    const html = 'Literal QZV0W stays intact, while <code>QZV1W</code> and <code>#</code> stay distinct.';
    const shielded = shieldInlineCode(html);
    expect(shielded.tokenTag).not.toBe('QZV');
    expect(shielded.maskedText).toContain('Literal QZV0W stays intact');

    const restored = unshieldTranslatedText(
      shielded.maskedText,
      shielded.codeTokens,
      shielded.tokenTag,
    );
    expect(restored.intact).toBe(true);
    expect(restored.html).toContain('Literal QZV0W stays intact');
    expect(restored.html).toContain('<code>QZV1W</code>');
    expect(restored.html).toContain('<code>#</code>');
  });

  it('splits segment boundaries cleanly without breaking balanced parentheses', () => {
    expect(splitSegmentBoundaries('each region consists of paths (')).toEqual({
      prefix: '',
      core: 'each region consists of paths',
      suffix: ' (',
    });
    expect(splitSegmentBoundaries('), crystals (')).toEqual({
      prefix: '), ',
      core: 'crystals',
      suffix: ' (',
    });
    expect(
      splitSegmentBoundaries('). (Robots are shown in their starting position.) For example:'),
    ).toEqual({
      prefix: '). ',
      core: '(Robots are shown in their starting position.) For example:',
      suffix: '',
    });
  });

  it('recovers automatically via DOM-segment translation when NMT drops or corrupts placeholders', async () => {
    const translations: Record<string, string> = {
      'Each region consists of paths': 'Каждая область состоит из путей',
      crystals: 'Кристаллы',
      robots: 'Роботы',
      'and shelters': 'И укрытия',
      '(Robots start on a path tile.)': '(Роботы начинают на плитке пути.)',
      'The sum is': 'Сумма равна',
    };

    const translateSpy = vi.fn(async (input: string) => {
      // Simulate a badly behaved NMT pass that mangles/drops placeholders on full-block input
      if (/QZV\d+W/.test(input)) {
        return 'Каждая область состоит из путей ([КЗВ0]), кристаллов () и укрытий (S).';
      }
      return translations[input] ?? `RU(${input})`;
    });
    (globalThis as Record<string, unknown>).Translator = {
      availability: vi.fn(async () => 'available'),
      create: vi.fn(async () => ({ translate: translateSpy })),
    };

    const vault = new InMemoryStorageVault();
    const tr = new ChromeBuiltInTranslator(vault);
    const block: ArticleBlock = {
      id: 'p1-b1',
      idx: 1,
      tag: 'p',
      html: 'Each region consists of paths (<code>.</code>), crystals (<code>#</code>), robots (<code>@</code>), and shelters (<code>S</code>). (Robots start on a path tile.)',
      text: 'Each region consists of paths (.), crystals (#), robots (@), and shelters (S). (Robots start on a path tile.)',
      role: 'rule',
      keep: true,
      easterEggs: [],
    };

    const res = await tr.translateBlock(block, 'recovery-p-1');
    expect(res.engine).toBe('chrome-builtin');
    expect(res.translatedHtml).toBe(
      'Каждая область состоит из путей (<code>.</code>), кристаллы (<code>#</code>), роботы (<code>@</code>), и укрытия (<code>S</code>). (Роботы начинают на плитке пути.)',
    );
    expect(res.translatedHtml).not.toMatch(/QZV|AOCCODE|КЗВ/);

    // Also works for <ul><li> blocks with <code><em>123</em></code>
    const listBlock: ArticleBlock = {
      id: 'p1-b2',
      idx: 2,
      tag: 'ul',
      html: '<li>The sum is <code><em>123</em></code>.</li><li><code>999</code></li>',
      text: 'The sum is 123.\n999',
      role: 'example-or-list',
      keep: true,
      easterEggs: [],
    };
    const callsBeforeList = translateSpy.mock.calls.length;
    const listRes = await tr.translateBlock(listBlock, 'recovery-ul-1');
    expect(listRes.translatedHtml).toBe(
      '<li>Сумма равна <code><em>123</em></code>.</li><li><code>999</code></li>',
    );
    // Pure-code second <li> (`<code>999</code>`) must NOT trigger any NMT call
    const listInputs = translateSpy.mock.calls.slice(callsBeforeList).map((c) => c[0]);
    expect(listInputs.every((s) => !s.includes('999'))).toBe(true);
  });

  it('rejects poisoned cached translations containing leaked AOCCODE/QZV placeholders and re-translates', async () => {
    const translateSpy = vi.fn(async (input: string) =>
      input.replace('Each region has paths', 'Каждая область имеет пути'),
    );
    (globalThis as Record<string, unknown>).Translator = {
      availability: vi.fn(async () => 'available'),
      create: vi.fn(async () => ({ translate: translateSpy })),
    };

    expect(hasLeakedPlaceholder('путей ([AOCCODE_0]), кристаллов ([AOCCODE_1]])', 'paths (.)')).toBe(
      true,
    );
    expect(hasLeakedPlaceholder('путей (<code>.</code>)', 'paths (<code>.</code>)')).toBe(false);

    const vault = new InMemoryStorageVault();
    await vault.set('translationCache', {
      'corrupt-cache-key': {
        blockId: 'p1-b9',
        translatedHtml: 'Каждая область имеет пути ([AOCCODE_0]).',
        translatedText: 'Каждая область имеет пути ([AOCCODE_0]).',
        engine: 'chrome-builtin',
        glossaryHits: [],
      },
    });

    const tr = new ChromeBuiltInTranslator(vault);
    const block: ArticleBlock = {
      id: 'p1-b9',
      idx: 9,
      tag: 'p',
      html: 'Each region has paths (<code>.</code>).',
      text: 'Each region has paths (.).',
      role: 'rule',
      keep: true,
      easterEggs: [],
    };

    const res = await tr.translateBlock(block, 'corrupt-cache-key');
    expect(translateSpy).toHaveBeenCalledTimes(1);
    expect(res.translatedHtml).toBe('Каждая область имеет пути (<code>.</code>).');
    expect(res.translatedHtml).not.toContain('AOCCODE');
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

  it('shields signed and spaced numeric AoC coordinates in <em> without shielding prose', () => {
    const shouldShield = [
      '57,-42',
      '11,-6',
      '57, -42',
      '0,0,-1',
      '-5,-10',
      '1,2,3',
      '1,2.5',
      '-42%',
      '+57',
      '12:30',
    ];
    for (const lit of shouldShield) {
      const shielded = shieldInlineCode(`Coordinate <em>${lit}</em> here.`);
      expect(shielded.codeTokens, `expected <em>${lit}</em> to be shielded`).toHaveLength(1);
      expect(shielded.codeTokens[0]?.html).toBe(`<em>${lit}</em>`);
    }

    const shouldNotShield = ['1. 2', 'hello', 'step 1'];
    for (const prose of shouldNotShield) {
      const shielded = shieldInlineCode(`Read <em>${prose}</em> now.`);
      expect(shielded.codeTokens, `expected <em>${prose}</em> NOT to be shielded`).toHaveLength(0);
    }
  });

  it('rejects fused placeholders like QZV0with while keeping valid suffix and punctuation boundaries intact', () => {
    const oneTok = shieldInlineCode('Move <code>1</code> with care.');
    const tag = oneTok.tokenTag ?? 'QZV';

    // Fused into following English word -> must NOT steal `w` from `with` or report intact: true
    const fused = unshieldTranslatedText(
      `Сдвиньте ${tag}0with осторожно`,
      oneTok.codeTokens,
      tag,
    );
    expect(fused.intact).toBe(false);
    expect(fused.html).not.toContain('<code>1</code>ith');

    const fusedLower = unshieldTranslatedText(
      `Сдвиньте ${tag.toLowerCase()}0with осторожно`,
      oneTok.codeTokens,
      tag,
    );
    expect(fusedLower.intact).toBe(false);

    // Multi-digit fused token must NOT backtrack `09` into `0` + `9with`
    const fusedMultiDigit = unshieldTranslatedText(
      `Сдвиньте ${tag}09with осторожно`,
      oneTok.codeTokens,
      tag,
    );
    expect(fusedMultiDigit.intact).toBe(false);

    // Valid boundaries still restore cleanly with intact: true
    for (const [sample, expectedHtml] of [
      [`${tag}0W.`, '<code>1</code>.'],
      [`${tag}0W,`, '<code>1</code>,'],
      [`${tag}0W-й`, '<code>1</code>-й'],
      [`${tag}0 W `, '<code>1</code> '],
    ] as const) {
      const res = unshieldTranslatedText(sample, oneTok.codeTokens, tag);
      expect(res.intact, `expected "${sample}" to be intact`).toBe(true);
      expect(res.html).toBe(expectedHtml);
    }

    const twoTok = shieldInlineCode('Swap <code>1</code> and <code>2</code>.');
    const twoTag = twoTok.tokenTag ?? 'QZV';
    for (const [sample, expectedHtml] of [
      [`${twoTag}0W ${twoTag}1W`, '<code>1</code> <code>2</code>'],
      [`${twoTag}0W${twoTag}1W`, '<code>1</code><code>2</code>'],
    ] as const) {
      const res = unshieldTranslatedText(sample, twoTok.codeTokens, twoTag);
      expect(res.intact, `expected "${sample}" to be intact`).toBe(true);
      expect(res.html).toBe(expectedHtml);
    }
  });

  it('detects leaked escalated QZVV/AOCCODEX placeholders even when base QZV/AOCCODE exists in originalHtml', () => {
    expect(
      hasLeakedPlaceholder(
        'Буквально QZV, но протекло QZVV0W.',
        'Literal QZV, with <code>#</code>.',
      ),
    ).toBe(true);
    expect(
      hasLeakedPlaceholder(
        'Буквально QZV0W и QZVV0W.',
        'Literal QZV0W and <code>#</code>.',
      ),
    ).toBe(true);
    expect(
      hasLeakedPlaceholder(
        'Буквально QZV0W и <code>#</code>.',
        'Literal QZV0W and <code>#</code>.',
      ),
    ).toBe(false);

    expect(
      hasLeakedPlaceholder(
        'Буквально AOCCODE, но протекло AOCCODEX0.',
        'Literal AOCCODE, with <code>#</code>.',
      ),
    ).toBe(true);
    expect(
      hasLeakedPlaceholder(
        'Буквально AOCCODE и <code>#</code>.',
        'Literal AOCCODE and <code>#</code>.',
      ),
    ).toBe(false);
  });
});
