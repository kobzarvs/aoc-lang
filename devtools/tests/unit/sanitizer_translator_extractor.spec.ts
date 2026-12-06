import { mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { InMemoryStorageVault } from '@/adapters/chromeStorageVault';
import BriefPane from '@/components/BriefPane.vue';
import type { ArticleBlock, PurifiedBrief, RawPuzzleSnapshot } from '@/core/domain/schemas';
import type { IStorageVault } from '@/core/ports';
import { DomPuzzleExtractor } from '@/core/extractor/domExtractor';
import { sanitizePuzzleHtml } from '@/core/extractor/htmlSanitizer';
import {
  DeterministicBriefPurifier,
  isPlausibleAnswerToken,
} from '@/core/extractor/testExtractor';
import { ChromeBuiltInTranslator } from '@/core/translator/chromeTranslator';
import { shieldInlineCode, unshieldTranslatedText } from '@/core/translator/codeShield';
import { FallbackGlossaryTranslator } from '@/core/translator/fallbackTranslator';

describe('Б13, NEW-D4, NEW-D5, NEW-D6: HTML Sanitizer, Translator, BriefPane & Extractor', () => {
  afterEach(() => {
    delete (globalThis as Record<string, unknown>).Translator;
  });

  it('sanitizes unsafe HTML, strips event handlers/scripts, and rewrites AoC links safely (Б13, NEW-D5)', () => {
    const dirty = [
      '<script>alert(1)</script>',
      '<img src="x" onerror="alert(2)">',
      '<svg onload="alert(3)"><circle /></svg>',
      '<a href="/2019/day/9" onclick="evil()" style="color:red">Intcode</a>',
      '<a href="2">Day 2</a>',
      '<a href="javascript:alert(4)">BadJS</a>',
      '<span title="secret egg" class="bad" style="font-size:4px">Easter</span>',
      '<code onclick="x">a &lt; b</code>',
    ].join(' ');

    const clean = sanitizePuzzleHtml(dirty, {
      baseUrl: 'https://adventofcode.com/2024/day/1',
    });

    expect(clean).not.toContain('<script');
    expect(clean).not.toContain('<img');
    expect(clean).not.toContain('<svg');
    expect(clean).not.toContain('onerror');
    expect(clean).not.toContain('onclick');
    expect(clean).not.toContain('javascript:');
    expect(clean).not.toContain('style=');
    expect(clean).toContain(
      '<a href="https://adventofcode.com/2019/day/9" target="_blank" rel="noopener noreferrer">Intcode</a>',
    );
    expect(clean).toContain(
      '<a href="https://adventofcode.com/2024/day/2" target="_blank" rel="noopener noreferrer">Day 2</a>',
    );
    expect(clean).toContain('BadJS');
    expect(clean).toContain('<span title="secret egg">Easter</span>');
    expect(clean).toContain('<code>a &lt; b</code>');

    // Unwrap sole outer <code> for <pre> blocks so BriefPane never produces <pre><code><code>
    expect(sanitizePuzzleHtml('<code>a\n<em>#</em></code>', { stripOuterCode: true })).toBe(
      'a\n<em>#</em>',
    );
  });

  it('preserves `$` characters verbatim inside codeShield (`$ cd ..`, `$\'`, `$$`, `$&`) (NEW-D4)', () => {
    const html =
      'Run <code>$ cd ..</code>, then inspect <code>$\'</code>, <code>$$</code>, and <code>$&amp;</code>.';
    const shielded = shieldInlineCode(html);
    expect(shielded.codeTokens).toHaveLength(4);

    const [t0, t1, t2, t3] = shielded.codeTokens.map((t) => t.placeholder);
    const restored = unshieldTranslatedText(
      `Выполните ${t0}, затем проверьте ${t1}, ${t2} и ${t3}.`,
      shielded.codeTokens,
      shielded.tokenTag,
    );
    expect(restored.html).toContain('<code>$ cd ..</code>');
    expect(restored.html).toContain("<code>$'</code>");
    expect(restored.html).toContain('<code>$$</code>');
    expect(restored.html).toContain('<code>$&amp;</code>');
    expect(restored.text).toContain('$ cd ..');
    expect(restored.text).toContain("$'");
    expect(restored.text).toContain('$$');
    expect(restored.text).toContain('$&');
  });

  it('deduplicates concurrent ensureReady(), avoids nested <li> duplication, sanitizes cache reads, and enforces quota caps', async () => {
    const createSpy = vi.fn(async () => ({
      translate: vi.fn(async (s: string) => `RU(${s})`),
    }));
    (globalThis as Record<string, unknown>).Translator = {
      availability: vi.fn(async () => 'available'),
      create: createSpy,
    };

    const vault = new InMemoryStorageVault();
    const tr = new ChromeBuiltInTranslator(vault);

    // Concurrent ensureReady() calls must instantiate only ONE Translator
    await Promise.all([tr.ensureReady(), tr.ensureReady(), tr.ensureReady()]);
    expect(createSpy).toHaveBeenCalledTimes(1);

    // Nested list must NOT duplicate inner <li>
    const listBlock: ArticleBlock = {
      id: '2024-1-p1-b0',
      idx: 0,
      tag: 'ul',
      html: '<li>Outer item<ul><li>Inner item</li></ul></li>',
      text: 'Outer item Inner item',
      role: 'example-or-list',
      keep: true,
      easterEggs: [],
    };
    const translatedList = await tr.translateBlock(listBlock, 'nested-list-key', {
      deferCacheWrite: true,
    });
    expect(translatedList.translatedHtml.match(/Inner item/g)).toHaveLength(1);
    expect(translatedList.translatedHtml).toContain('<ul><li>RU(Inner item)</li></ul>');

    // Deferred cache writes only hit storage once when flushCache() runs
    const setSpy = vi.spyOn(vault, 'set');
    await tr.flushCache();
    expect(setSpy).toHaveBeenCalledTimes(1);

    // Compact persisted cache omits redundant originalHtml/originalText
    const storedCache = await vault.get('translationCache');
    expect(storedCache?.['nested-list-key']?.originalHtml).toBeUndefined();
    expect(storedCache?.['nested-list-key']?.originalText).toBeUndefined();

    // Poisoned cached translation must be sanitized on read
    await vault.set('translationCache', {
      'poisoned-key': {
        blockId: '2024-1-p1-b1',
        translatedHtml: 'Safe <script>evil()</script><a href="javascript:alert(1)">link</a>',
        translatedText: 'Safe link',
        engine: 'chrome-builtin',
        glossaryHits: [],
      },
    });
    const readBack = await tr.translateBlock(
      { ...listBlock, id: '2024-1-p1-b1', tag: 'p', html: 'orig', text: 'orig' },
      'poisoned-key',
    );
    expect(readBack.translatedHtml).not.toContain('<script');
    expect(readBack.translatedHtml).not.toContain('javascript:');
    expect(readBack.originalHtml).toBe('orig');

    // Cache eviction caps entries <= 150 and bytes <= 512 KB
    for (let i = 0; i < 165; i += 1) {
      await tr.translateBlock(
        { ...listBlock, id: `b-${i}`, tag: 'p', html: `Line ${i}`, text: `Line ${i}` },
        `k-${i}`,
        { deferCacheWrite: true },
      );
    }
    await tr.flushCache();
    const capped = (await vault.get('translationCache')) ?? {};
    expect(Object.keys(capped).length).toBeLessThanOrEqual(150);
    expect(new TextEncoder().encode(JSON.stringify(capped)).byteLength).toBeLessThanOrEqual(
      512 * 1024,
    );
  });

  it('shields <code> elements in FallbackGlossaryTranslator', async () => {
    const fb = new FallbackGlossaryTranslator();
    const blk: ArticleBlock = {
      id: '2024-1-p1-b2',
      idx: 2,
      tag: 'p',
      html: 'For example, check <code>How many</code> and <a href="/2024/day/1">How many</a>.',
      text: 'For example, check How many and How many.',
      role: 'rule',
      keep: true,
      easterEggs: [],
    };
    const res = await fb.translateBlock(blk, 'fb-1');
    expect(res.translatedHtml).toContain('Например,');
    expect(res.translatedHtml).toContain('<code>How many</code>');
    expect(res.translatedHtml).toContain('href="https://adventofcode.com/2024/day/1"');
  });

  it('renders <ol>, avoids <pre><code><code>, resets expandedLore on puzzle change, and supports arrow keys on tabs in BriefPane', async () => {
    const makeBrief = (day: number): PurifiedBrief => ({
      year: 2024,
      day,
      title: `Day ${day}`,
      primaryExampleInput: '1\n2',
      expectsAsciiArt: false,
      testCases: [],
      parts: [
        {
          part: 1,
          heading: `--- Day ${day} ---`,
          isStoryEpilogue: false,
          totalBlocks: 3,
          hiddenLoreBlocks: 1,
          questionBlock: null,
          items: [
            {
              kind: 'lore-group',
              id: `lore-2024-${day}-p1-b0`,
              role: 'fluff-preamble',
              blocks: [
                {
                  id: `2024-${day}-p1-b0`,
                  idx: 0,
                  tag: 'ol',
                  html: '<li>Lore step</li>',
                  text: 'Lore step',
                  role: 'fluff-preamble',
                  keep: false,
                  easterEggs: [],
                },
              ],
            },
            {
              kind: 'block',
              block: {
                id: `2024-${day}-p1-b1`,
                idx: 1,
                tag: 'ol',
                html: '<li>First rule</li><li>Second rule</li>',
                text: 'First rule Second rule',
                role: 'example-or-list',
                keep: true,
                easterEggs: [],
              },
            },
            {
              kind: 'block',
              block: {
                id: `2024-${day}-p1-b2`,
                idx: 2,
                tag: 'pre',
                html: '123\n456',
                text: '123\n456',
                role: 'example-or-list',
                keep: true,
                easterEggs: [],
              },
            },
          ],
        },
      ],
    });

    const makeSnap = (day: number): RawPuzzleSnapshot => ({
      url: `https://adventofcode.com/2024/day/${day}`,
      isPuzzlePage: true,
      isCalendarPage: false,
      year: 2024,
      day,
      maxDays: 25,
      isFinalDay: false,
      title: `Day ${day}`,
      userLabel: 'Player',
      userHash: 'u1',
      stars: 0,
      solvedAnswers: { part1: null, part2: null },
      activeSubmitLevel: 1,
      hasInputLink: true,
      parts: [],
    });

    const wrapper = mount(BriefPane, {
      props: {
        snapshot: makeSnap(1),
        brief: makeBrief(1),
        viewMode: 'en',
        translationProgress: { availability: 'fallback', downloadPercent: null, engineLabel: 'Test' },
        translatedBlocks: {},
        translating: false,
      },
    });

    expect(wrapper.find('ol.rule-list').exists()).toBe(true);
    expect(wrapper.find('pre code code').exists()).toBe(false);

    // Tablist keyboard accessibility
    const ruTab = wrapper.get('[data-testid="mode-ru"]');
    const enTab = wrapper.get('[data-testid="mode-en"]');
    expect(ruTab.attributes('role')).toBe('tab');
    expect(enTab.attributes('aria-selected')).toBe('true');
    await enTab.trigger('keydown', { key: 'ArrowLeft' });
    expect(wrapper.emitted('setViewMode')?.[0]).toEqual(['ru']);

    // Expand lore -> switch puzzle -> expandedLore resets!
    await wrapper.get('.lore-toggle').trigger('click');
    expect(wrapper.find('.lore-body ol.lore-list').exists()).toBe(true);

    await wrapper.setProps({ snapshot: makeSnap(2), brief: makeBrief(2) });
    expect(wrapper.find('.lore-body').exists()).toBe(false);
    wrapper.unmount();
  });

  it('fixes readPreInputText mixed-inline-code truncation, comma-joined/single-letter answers, and wider UL headers (NEW-D6)', () => {
    const extractor = new DomPuzzleExtractor();
    const purifier = new DeterministicBriefPurifier();

    expect(isPlausibleAnswerToken('co,de,ka,ta')).toBe(true);
    expect(isPlausibleAnswerToken('aaa,aoc,bbb,ccc')).toBe(true);
    expect(isPlausibleAnswerToken('A')).toBe(true);

    const doc = new DOMParser().parseFromString(
      `<html><body><main><article class="day-desc">
        <h2>--- Day 23: LAN Party ---</h2>
        <p>Your puzzle input is a list of connections. For example:</p>
        <pre>kh-tc\nqp-<code>kh</code>\nde-cg</pre>
        <p>The password is <code><em>co,de,ka,ta</em></code>.</p>
        <p>Here are some examples:</p>
        <ul>
          <li><code>abc</code> gives <code><em>A</em></code>.</li>
        </ul>
        <p>What is the password?</p>
      </article></main></body></html>`,
      'text/html',
    );
    const snap = extractor.extract(doc, 'https://adventofcode.com/2024/day/23');
    const brief = purifier.purify(snap);

    const preCase = brief.testCases.find((tc) => tc.source === 'pre+code-em');
    expect(preCase?.input).toBe('kh-tc\nqp-kh\nde-cg');
    expect(preCase?.expectedAnswer).toBe('co,de,ka,ta');

    const ulCase = brief.testCases.find((tc) => tc.source === 'ul-li+code-em');
    expect(ulCase?.input).toBe('abc');
    expect(ulCase?.expectedAnswer).toBe('A');
  });

  it('Н-28: avoids placeholder collisions with literal [[C0]] prose and prevents cascading replacement inside <code>', () => {
    const html = 'Literal [[C0]] stays intact, while <code>[[C1]]</code> and <code>x</code> stay distinct.';
    const { maskedText, codeTokens, tokenTag } = shieldInlineCode(html);
    expect(maskedText).toContain('[[C0]]');
    expect(codeTokens).toHaveLength(2);

    const restored = unshieldTranslatedText(maskedText, codeTokens, tokenTag);
    expect(restored.html).toContain('Literal [[C0]] stays intact');
    expect(restored.html).toContain('<code>[[C1]]</code>');
    expect(restored.html).toContain('<code>x</code>');
    expect(restored.text).toBe('Literal [[C0]] stays intact, while [[C1]] and x stay distinct.');
  });

  it('Н-29, Н-25 & Н-34: keeps <pre> inside <li> untranslated, falls back on translate timeout, and preserves cache writes on vault error', async () => {
    const innerVault = new InMemoryStorageVault();
    let failCacheSave = true;
    const flakyVault: IStorageVault = {
      get: (k) => innerVault.get(k),
      set: async (k, v) => {
        if (k === 'translationCache' && failCacheSave) {
          throw new Error('QuotaExceededError');
        }
        return innerVault.set(k, v);
      },
      getRecord: (ns, id) => innerVault.getRecord(ns, id),
      setRecord: (ns, id, val) => innerVault.setRecord(ns, id, val),
      removeRecord: (ns, id) => innerVault.removeRecord(ns, id),
      listRecordIds: (ns) => innerVault.listRecordIds(ns),
    };

    const translateCalls: string[] = [];
    (globalThis as Record<string, unknown>).Translator = {
      availability: vi.fn(async () => 'available'),
      create: vi.fn(async () => ({
        translate: vi.fn(async (input: string) => {
          translateCalls.push(input);
          if (input.includes('HANG_FOREVER')) {
            return new Promise<string>(() => {
              // intentionally never settles
            });
          }
          return `RU(${input})`;
        }),
      })),
    };

    const tr = new ChromeBuiltInTranslator(flakyVault);
    await tr.ensureReady();

    // Н-29: <pre> inside <li> must NOT be sent to translator and must keep multiline formatting
    const liWithPre: ArticleBlock = {
      id: '2026-4-p1-b1',
      idx: 1,
      tag: 'ul',
      html: '<li>For example:<pre>1 2\n3 4</pre></li>',
      text: 'For example:\n1 2\n3 4',
      role: 'example-or-list',
      keep: true,
      easterEggs: [],
    };
    const translated = await tr.translateBlock(liWithPre, 'li-pre-key', {
      deferCacheWrite: true,
    });
    expect(translateCalls.every((c) => !c.includes('1 2'))).toBe(true);
    expect(translated.translatedHtml).toContain('RU(For example:)');
    expect(translated.translatedHtml).toContain('<pre>1 2\n3 4</pre>');

    // Н-34: failed flushCache keeps pending writes so next flush persists them
    await tr.flushCache();
    expect(await innerVault.get('translationCache')).toBeUndefined();
    failCacheSave = false;
    await tr.flushCache();
    const persisted = await innerVault.get('translationCache');
    expect(persisted?.['li-pre-key']?.translatedHtml).toContain('<pre>1 2\n3 4</pre>');

    // Н-25: hung translate() times out cleanly and falls back to offline glossary
    vi.useFakeTimers();
    try {
      const hangBlk: ArticleBlock = {
        id: '2026-4-p1-b2',
        idx: 2,
        tag: 'p',
        html: 'For example, HANG_FOREVER in your puzzle input.',
        text: 'For example, HANG_FOREVER in your puzzle input.',
        role: 'rule',
        keep: true,
        easterEggs: [],
      };
      const pending = tr.translateBlock(hangBlk, 'hang-key');
      await vi.advanceTimersByTimeAsync(8_500);
      const fallbackRes = await pending;
      expect(fallbackRes.engine).toBe('fallback-glossary');
      expect(fallbackRes.translatedHtml).toContain('Например,');
    } finally {
      vi.useRealTimers();
    }
  });
});
