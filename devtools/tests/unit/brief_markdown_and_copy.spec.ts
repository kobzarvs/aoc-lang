import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, describe, expect, it, vi } from 'vitest';
import BriefPane from '@/components/BriefPane.vue';
import type { PurifiedBrief, RawPuzzleSnapshot, TranslatedBlock } from '@/core/domain/schemas';
import { copyTextToClipboard, formatBriefForLlm } from '@/core/extractor/briefMarkdown';

function makeSampleBrief(): PurifiedBrief {
  return {
    year: 2024,
    day: 6,
    title: 'Robot Shelters',
    primaryExampleInput: '.#@S\n....',
    expectsAsciiArt: false,
    testCases: [],
    parts: [
      {
        part: 1,
        heading: '--- Day 6: Robot Shelters ---',
        isStoryEpilogue: false,
        totalBlocks: 5,
        hiddenLoreBlocks: 1,
        questionBlock: null,
        items: [
          {
            kind: 'lore-group',
            id: 'lore-2024-6-p1-b0',
            role: 'fluff-preamble',
            blocks: [
              {
                id: '2024-6-p1-b0',
                idx: 0,
                tag: 'p',
                html: 'The Elves are celebrating at the North Pole with hot cocoa.',
                text: 'The Elves are celebrating at the North Pole with hot cocoa.',
                role: 'fluff-preamble',
                keep: false,
                easterEggs: [],
              },
            ],
          },
          {
            kind: 'block',
            block: {
              id: '2024-6-p1-b1',
              idx: 1,
              tag: 'p',
              html: 'Each region consists of paths (<code>.</code>), crystals (<code>#</code>), robots (<code>@</code>), and shelters (<code>S</code>). For example:',
              text: 'Each region consists of paths (.), crystals (#), robots (@), and shelters (S). For example:',
              role: 'rule',
              keep: true,
              easterEggs: [{ text: 'shelters', title: 'secret elf joke' }],
            },
          },
          {
            kind: 'block',
            block: {
              id: '2024-6-p1-b2',
              idx: 2,
              tag: 'pre',
              html: '  .<em>#</em>@S\n  ....\n',
              text: '  .#@S\n  ....',
              role: 'example-or-list',
              keep: true,
              easterEggs: [],
            },
          },
          {
            kind: 'block',
            block: {
              id: '2024-6-p1-b3',
              idx: 3,
              tag: 'ul',
              html: '<li>First rule with <code><em>42</em></code>.<pre>1 2\n3 4</pre><ul><li>Nested item</li></ul></li><li>Second rule with <em><code>99</code></em>.</li>',
              text: 'First rule with 42. 1 2 3 4 Nested item Second rule with 99.',
              role: 'example-or-list',
              keep: true,
              easterEggs: [],
            },
          },
          {
            kind: 'block',
            block: {
              id: '2024-6-p1-b4',
              idx: 4,
              tag: 'p',
              html: '<em>How many crystals are collected?</em>',
              text: 'How many crystals are collected?',
              role: 'question',
              keep: true,
              easterEggs: [],
            },
          },
        ],
      },
      {
        part: 2,
        heading: '--- Part Two ---',
        isStoryEpilogue: true,
        totalBlocks: 1,
        hiddenLoreBlocks: 1,
        questionBlock: null,
        items: [
          {
            kind: 'lore-group',
            id: 'lore-2024-6-p2-b0',
            role: 'fluff-epilogue',
            blocks: [
              {
                id: '2024-6-p2-b0',
                idx: 0,
                tag: 'p',
                html: 'Santa waves goodbye from the sleigh!',
                text: 'Santa waves goodbye from the sleigh!',
                role: 'fluff-epilogue',
                keep: false,
                easterEggs: [],
              },
            ],
          },
        ],
      },
    ],
  };
}

function makeSnap(isPuzzlePage = true): RawPuzzleSnapshot {
  return {
    url: isPuzzlePage ? 'https://adventofcode.com/2024/day/6' : 'https://adventofcode.com/2024',
    isPuzzlePage,
    isCalendarPage: !isPuzzlePage,
    year: 2024,
    day: isPuzzlePage ? 6 : null,
    maxDays: 25,
    isFinalDay: false,
    title: 'Robot Shelters',
    userLabel: 'Player',
    userHash: 'u1',
    stars: 0,
    solvedAnswers: { part1: null, part2: null },
    activeSubmitLevel: 1,
    hasInputLink: true,
    parts: [],
  };
}

describe('formatBriefForLlm & BriefPane LLM copy button', () => {
  const originalClipboard = navigator.clipboard;

  afterEach(() => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: originalClipboard,
    });
    vi.restoreAllMocks();
  });

  it('formats purified brief as clean Markdown for LLM without elf lore, epilogues, or easter eggs', () => {
    const brief = makeSampleBrief();
    const mdEn = formatBriefForLlm(brief, { viewMode: 'en' });

    expect(mdEn).toContain('# Advent of Code 2024, Day 6: Robot Shelters');
    expect(mdEn).toContain('## Part 1');
    // Pure lore & epilogue parts must be omitted completely
    expect(mdEn).not.toContain('North Pole');
    expect(mdEn).not.toContain('hot cocoa');
    expect(mdEn).not.toContain('Santa waves goodbye');
    expect(mdEn).not.toContain('## Part 2');
    expect(mdEn).not.toContain('secret elf joke');

    // Inline code and highlighted answers preserved cleanly in Markdown
    expect(mdEn).toContain(
      'Each region consists of paths (`.`), crystals (`#`), robots (`@`), and shelters (`S`). For example:',
    );
    // Fenced <pre> preserves leading spaces and strips inner <em>
    expect(mdEn).toContain('```text\n  .#@S\n  ....\n```');
    // Nested list & <pre> inside <li>
    expect(mdEn).toContain('- First rule with **`42`**.');
    expect(mdEn).toContain('  ```text\n  1 2\n  3 4\n  ```');
    expect(mdEn).toContain('  - Nested item');
    expect(mdEn).toContain('- Second rule with **`99`**.');
    expect(mdEn).toContain('**How many crystals are collected?**');
  });

  it('uses translated RU blocks when viewMode is ru while keeping <pre> examples verbatim', () => {
    const brief = makeSampleBrief();
    const translatedBlocks: Record<string, TranslatedBlock> = {
      '2024-6-p1-b1': {
        blockId: '2024-6-p1-b1',
        originalHtml: '',
        originalText: '',
        translatedHtml:
          'Каждая область состоит из путей (<code>.</code>), кристаллов (<code>#</code>), роботов (<code>@</code>) и укрытий (<code>S</code>). Например:',
        translatedText: '',
        engine: 'chrome-builtin',
        glossaryHits: [],
      },
      '2024-6-p1-b4': {
        blockId: '2024-6-p1-b4',
        originalHtml: '',
        originalText: '',
        translatedHtml: 'Сколько кристаллов собрано?',
        translatedText: '',
        engine: 'chrome-builtin',
        glossaryHits: [],
      },
    };

    const mdRu = formatBriefForLlm(brief, { viewMode: 'ru', translatedBlocks });
    expect(mdRu).toContain('## Часть 1');
    expect(mdRu).toContain(
      'Каждая область состоит из путей (`.`), кристаллов (`#`), роботов (`@`) и укрытий (`S`). Например:',
    );
    expect(mdRu).toContain('```text\n  .#@S\n  ....\n```');
    expect(mdRu).toContain('Сколько кристаллов собрано?');
    expect(mdRu).not.toContain('North Pole');
  });

  it('handles inline backticks, fenced backticks inside <pre>, and <ol> numbering safely', () => {
    const brief: PurifiedBrief = {
      year: 2025,
      day: 2,
      title: 'Day 2',
      primaryExampleInput: null,
      expectsAsciiArt: false,
      testCases: [],
      parts: [
        {
          part: 1,
          heading: '--- Day 2 ---',
          isStoryEpilogue: false,
          totalBlocks: 3,
          hiddenLoreBlocks: 0,
          questionBlock: null,
          items: [
            {
              kind: 'block',
              block: {
                id: 'b0',
                idx: 0,
                tag: 'p',
                html: 'Token <code>`x`</code> and <code>2</code><sup>3</sup>.',
                text: 'Token `x` and 2^3.',
                role: 'rule',
                keep: true,
                easterEggs: [],
              },
            },
            {
              kind: 'block',
              block: {
                id: 'b1',
                idx: 1,
                tag: 'pre',
                html: '```fence```\nline2',
                text: '```fence```\nline2',
                role: 'example-or-list',
                keep: true,
                easterEggs: [],
              },
            },
            {
              kind: 'block',
              block: {
                id: 'b2',
                idx: 2,
                tag: 'ol',
                html: '<li>Alpha</li><li>Beta</li>',
                text: 'Alpha Beta',
                role: 'example-or-list',
                keep: true,
                easterEggs: [],
              },
            },
          ],
        },
      ],
    };

    const md = formatBriefForLlm(brief, { viewMode: 'en' });
    expect(md).toContain('# Advent of Code 2025, Day 2\n');
    expect(md).not.toContain('Day 2: Day 2');
    expect(md).toContain('Token `` `x` `` and `2`^3.');
    expect(md).toContain('````text\n```fence```\nline2\n````');
    expect(md).toContain('1. Alpha\n2. Beta');
  });

  it('preserves exact whitespace inside single/multi-backtick inline code spans while collapsing prose spaces', () => {
    const brief: PurifiedBrief = {
      year: 2024,
      day: 10,
      title: 'Whitespace Grids',
      primaryExampleInput: null,
      expectsAsciiArt: false,
      testCases: [],
      parts: [
        {
          part: 1,
          heading: '--- Day 10: Whitespace Grids ---',
          isStoryEpilogue: false,
          totalBlocks: 2,
          hiddenLoreBlocks: 0,
          questionBlock: null,
          items: [
            {
              kind: 'block',
              block: {
                id: 'ws-p1',
                idx: 0,
                tag: 'p',
                html: '  Pattern   <code>#   #</code>  and\t\ttabs <code>a\t\tb</code>, blank <code>   </code>, ticks <code>`a   b`</code>, padded <code>  x  </code>.  ',
                text: '',
                role: 'rule',
                keep: true,
                easterEggs: [],
              },
            },
            {
              kind: 'block',
              block: {
                id: 'ws-p2',
                idx: 1,
                tag: 'p',
                html: '<code>   </code>',
                text: '   ',
                role: 'rule',
                keep: true,
                easterEggs: [],
              },
            },
          ],
        },
      ],
    };

    const md = formatBriefForLlm(brief, { viewMode: 'en' });
    expect(md).toContain(
      'Pattern `#   #` and tabs `a\t\tb`, blank `   `, ticks `` `a   b` ``, padded `   x   `.',
    );
    expect(md).toContain('\n\n`   `');
  });

  it('uses CommonMark-compliant cumulative continuation indentation for ordered lists (1. and 10.)', () => {
    const items = Array.from({ length: 9 }, (_, i) =>
      i === 0
        ? '<li>First line<br>Continued line<pre>a\nb</pre><ul><li>Nested bullet<pre>sub</pre></li></ul></li>'
        : `<li>Item ${i + 1}</li>`,
    );
    items.push(
      '<li>Tenth line<br>Tenth continuation<pre>x\ny</pre><ul><li>Tenth nested</li></ul><ol><li>Sub one<br>Sub cont</li></ol></li>',
    );

    const brief: PurifiedBrief = {
      year: 2024,
      day: 11,
      title: 'Ordered Lists',
      primaryExampleInput: null,
      expectsAsciiArt: false,
      testCases: [],
      parts: [
        {
          part: 1,
          heading: '--- Day 11: Ordered Lists ---',
          isStoryEpilogue: false,
          totalBlocks: 1,
          hiddenLoreBlocks: 0,
          questionBlock: null,
          items: [
            {
              kind: 'block',
              block: {
                id: 'ol-1',
                idx: 0,
                tag: 'ol',
                html: items.join(''),
                text: '',
                role: 'example-or-list',
                keep: true,
                easterEggs: [],
              },
            },
          ],
        },
      ],
    };

    const md = formatBriefForLlm(brief, { viewMode: 'en' });
    // `1. ` requires 3 spaces for continuation, <pre>, and nested lists; grandchild bullet needs 3 + 2 = 5 spaces
    expect(md).toContain(
      [
        '1. First line',
        '   Continued line',
        '',
        '   ```text',
        '   a',
        '   b',
        '   ```',
        '   - Nested bullet',
        '',
        '     ```text',
        '     sub',
        '     ```',
      ].join('\n'),
    );

    // `10. ` requires 4 spaces for continuation, <pre>, and nested lists; nested `1. ` needs 4 + 3 = 7 spaces
    expect(md).toContain(
      [
        '10. Tenth line',
        '    Tenth continuation',
        '',
        '    ```text',
        '    x',
        '    y',
        '    ```',
        '    - Tenth nested',
        '    1. Sub one',
        '       Sub cont',
      ].join('\n'),
    );
  });

  it('falls back to document.execCommand copy when navigator.clipboard rejects', async () => {
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        writeText: vi.fn(async () => {
          throw new Error('Permissions-Policy blocked');
        }),
      },
    });
    const execSpy = vi.fn(() => true);
    (document as Document & { execCommand?: (cmd: string) => boolean }).execCommand = execSpy;

    const ok = await copyTextToClipboard('hello llm');
    expect(ok).toBe(true);
    expect(execSpy).toHaveBeenCalledWith('copy');
  });

  it('copies purified brief from BriefPane button even when lore is expanded, and hides button on non-puzzle pages', async () => {
    const writeText = vi.fn(async (_text: string) => undefined);
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    });

    const wrapper = mount(BriefPane, {
      props: {
        snapshot: makeSnap(true),
        brief: makeSampleBrief(),
        viewMode: 'en',
        translationProgress: {
          availability: 'ready',
          downloadPercent: 100,
          engineLabel: 'Chrome TranslateKit (локально EN → RU)',
        },
        translatedBlocks: {},
        translating: false,
      },
    });

    // Expand lore pill in UI — copied LLM summary must STILL exclude elf fluff
    await wrapper.get('.lore-toggle').trigger('click');
    expect(wrapper.find('.lore-body').exists()).toBe(true);

    const copyBtn = wrapper.get('[data-testid="copy-brief-btn"]');
    expect(copyBtn.text()).toContain('Копировать для LLM');

    await copyBtn.trigger('click');
    await flushPromises();

    expect(writeText).toHaveBeenCalledTimes(1);
    const copiedText = writeText.mock.calls[0]?.[0] ?? '';
    expect(copiedText).toContain('# Advent of Code 2024, Day 6: Robot Shelters');
    expect(copiedText).toContain('```text\n  .#@S\n  ....\n```');
    expect(copiedText).not.toContain('North Pole');
    expect(copiedText).not.toContain('Santa waves goodbye');
    expect(copyBtn.text()).toContain('Скопировано');
    expect(wrapper.emitted('briefCopied')?.[0]).toEqual([{ mode: 'en', ok: true }]);

    // Switching view mode resets copied visual state
    await wrapper.setProps({ viewMode: 'ru' });
    expect(copyBtn.text()).toContain('Копировать для LLM');

    // Non-puzzle page hides the copy button
    await wrapper.setProps({ snapshot: makeSnap(false), brief: null });
    expect(wrapper.find('[data-testid="copy-brief-btn"]').exists()).toBe(false);

    wrapper.unmount();
  });
});
