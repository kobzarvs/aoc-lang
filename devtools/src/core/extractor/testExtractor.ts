import type {
  PurifiedBrief,
  PurifiedPartBrief,
  RawPuzzleSnapshot,
  TestCase,
} from '../domain/schemas';
import type { IBriefPurifier } from '../ports';
import {
  classifyArticleBlocks,
  getNonEmptyArticleChildren,
  groupPurifiedBlocks,
} from './fluffFilter';

const ENG_NUMBERS: Record<string, string> = {
  zero: '0',
  one: '1',
  two: '2',
  three: '3',
  four: '4',
  five: '5',
  six: '6',
  seven: '7',
  eight: '8',
  nine: '9',
  ten: '10',
  eleven: '11',
  twelve: '12',
};

const DIAGRAM_PREV_RE =
  /(visually,\s*(?:they|the|it)|arranged like this|irrelevant characters have (?:again )?been replaced|here's the same .* again|same example from before, but|here is one way|one way to achieve that is like this|so, the first few \w+ look like this|here is what .* does|here are all of the buttons that would be pressed|here is a shortest sequence|converting .* to .* produces|after \d+ seconds? has elapsed looks like this|only relevant robots are|timeline where the particle|incoming tachyon beam .* extends|two new beams are emitted|beams continue downward|dumping tachyons into|until all of the tachyon beams|marked with x)/i;

const DIAGRAM_NEXT_RE =
  /(irrelevant characters have (?:again )?been replaced .* in the above diagram|in the above diagram)/i;

const TRACE_PRE_RE =
  /(^(?:Initial state|After \d+ seconds?|Remove \d+ rolls? of paper|Step \d+):|\^\s+(?:initial|robot)\b|^\s*\+-{2,}\+)/m;

const EXCLUDED_ANSWER_TOKENS = new Set([
  'XMAS',
  'X-MAS',
  'adv',
  'bxl',
  'bst',
  'jnz',
  'bxc',
  'out',
  'bdv',
  'cdv',
]);

const CAPTION_WORD_RE =
  /\b(?:each of these [\w\s]+? contains|each contain|contains)\s+(zero|one|two|three|four|five|six|seven|eight|nine|ten|\d+)\s+\w+/i;

const PART1_REUSE_RE =
  /\b(above example|example above|example from before|same example|previous example|earlier example|example list above)\b/i;

const UL_EXAMPLE_HEADER_RE =
  /^(?:for example(?:,\s*suppose[^:]*)?:|here are (?:some|a few(?: more)?|more|the other|several|the first positions of [\w\s-]+ for all of the above) examples[^:]*:)$/i;

const LEGACY_VERB_RE =
  /\b(?:both\s+)?(?:also\s+)?(?:produces?(?:\s+a\s+\w+\s+of)?|results?\s+in(?:\s+\w+)?|becomes?|causes\s+.*?\s+position)\s*$/i;

const ASCII_ART_HINT_RE =
  /\b(eight capital letters|what capital letters|what letters appear|render the image|crt|letters on your screen)\b/i;

function getNonWhitespaceChildNodes(el: Element): ChildNode[] {
  return Array.from(el.childNodes).filter(
    (node) => !(node.nodeType === 3 && (node.textContent?.trim() ?? '') === ''),
  );
}

/**
 * Extracts inline answer highlights (`<code><em>ANS</em></code>` or `<em><code>ANS</code></em>`),
 * strictly skipping `<pre>` blocks and requiring the inner highlight tag to be the sole non-ws child.
 */
export function extractInlineAnswerHighlights(root: Element): string[] {
  const vals: string[] = [];

  const walk = (el: Element) => {
    const tag = el.tagName.toLowerCase();
    if (tag === 'pre') return;

    if (tag === 'code') {
      const nonWs = getNonWhitespaceChildNodes(el);
      if (nonWs.length === 1 && nonWs[0]?.nodeType === 1) {
        const child = nonWs[0] as Element;
        if (child.tagName.toLowerCase() === 'em') {
          const text = child.textContent?.trim() ?? '';
          if (text) vals.push(text);
          return;
        }
      }
    }

    if (tag === 'em') {
      const nonWs = getNonWhitespaceChildNodes(el);
      if (nonWs.length === 1 && nonWs[0]?.nodeType === 1) {
        const child = nonWs[0] as Element;
        if (child.tagName.toLowerCase() === 'code') {
          const text = child.textContent?.trim() ?? '';
          if (text) vals.push(text);
          return;
        }
      }
    }

    for (const child of Array.from(el.children)) {
      walk(child);
    }
  };

  walk(root);
  return vals;
}

export function isPlausibleAnswerToken(val: string): boolean {
  if (!val || val.length > 64) return false;
  if (/\s/.test(val)) return false;
  if (/^-?\d+(?:,-?\d+)*$/.test(val)) return true;
  if (/^[A-Za-z0-9_-]+(?:,[A-Za-z0-9_-]+)+$/.test(val)) return true;
  if (/^[A-Za-z]$/.test(val)) return true;
  if (/^[A-Za-z0-9_-]{2,}$/.test(val) && !EXCLUDED_ANSWER_TOKENS.has(val)) return true;
  return false;
}

function scorePreAsInput(
  preEl: Element,
  prevPText: string,
  prev2PText: string,
  nextPText: string,
  idxAmongPres: number,
): number {
  const raw = preEl.textContent ?? '';
  if (preEl.querySelector('em.star')) return -100;
  // Continuation ellipsis after alphanumeric text (e.g. `roygbvroygbv...`), NOT a `.`-grid!
  if (/[A-Za-z0-9]\.\.\.\s*$/.test(raw)) return -80;
  if (TRACE_PRE_RE.test(raw)) return -60;

  const emsInPre = preEl.querySelectorAll('em');
  const lines = raw.split('\n').filter((ln) => ln.trim().length > 0);
  if (
    emsInPre.length > 0 &&
    lines.length >= 4 &&
    (lines[lines.length - 1]?.startsWith('   ') ?? false) &&
    !(lines[0]?.startsWith(' ') ?? false)
  ) {
    return -60;
  }

  if (DIAGRAM_PREV_RE.test(prevPText) || DIAGRAM_NEXT_RE.test(nextPText)) return -45;

  let score = 10;
  const combinedPrev = `${prev2PText} ${prevPText}`.toLowerCase();
  if (combinedPrev.includes('your puzzle input')) score += 45;
  if (
    /\b(for example|some example|suppose .* following|consider again the example|same example lists? again|example from before)\b/i.test(
      prevPText,
    )
  ) {
    score += 40;
  }
  if (idxAmongPres === 0) score += 15;
  return score;
}

function extractLegacyLiCases(liEl: Element): Array<{ input: string; expected: string }> {
  const tokens: Array<{ kind: 'text' | 'code'; val: string }> = [];
  for (const node of Array.from(liEl.childNodes)) {
    if (node.nodeType === 3) {
      tokens.push({ kind: 'text', val: node.textContent ?? '' });
    } else if (node.nodeType === 1) {
      const el = node as Element;
      if (el.tagName.toLowerCase() === 'code') {
        tokens.push({ kind: 'code', val: el.textContent?.trim() ?? '' });
      } else {
        const innerCode = el.querySelector('code');
        if (innerCode) {
          tokens.push({ kind: 'code', val: innerCode.textContent?.trim() ?? '' });
        } else {
          tokens.push({ kind: 'text', val: el.textContent ?? '' });
        }
      }
    }
  }

  for (let i = 0; i < tokens.length - 1; i += 1) {
    const cur = tokens[i]!;
    const nxt = tokens[i + 1]!;
    if (cur.kind === 'text' && nxt.kind === 'code' && LEGACY_VERB_RE.test(cur.val)) {
      const expected = nxt.val;
      const inputs = tokens
        .slice(0, i)
        .filter((t) => t.kind === 'code' && t.val.length > 0)
        .map((t) => t.val);
      if (inputs.length > 0 && isPlausibleAnswerToken(expected)) {
        return inputs.map((input) => ({ input, expected }));
      }
    }
  }

  return [];
}

function readPreInputText(preEl: Element): string {
  const nonWs = getNonWhitespaceChildNodes(preEl);
  const soleCode =
    nonWs.length === 1 &&
    nonWs[0]?.nodeType === 1 &&
    (nonWs[0] as Element).tagName.toLowerCase() === 'code'
      ? (nonWs[0] as Element)
      : null;
  const raw = (soleCode ?? preEl).textContent ?? '';
  return raw.replace(/\r/g, '').replace(/\n$/, '');
}

export function extractTestCasesFromArticles(
  articles: Array<{ part: 1 | 2; element: Element }>,
  isFinalDay: boolean,
): { testCases: TestCase[]; primaryExampleInput: string | null } {
  const allCases: TestCase[] = [];
  let part1PrimaryInput: string | null = null;

  for (const { part, element: art } of articles) {
    const blocks = getNonEmptyArticleChildren(art);
    if (blocks.length === 0) continue;

    const lastBlockText = blocks[blocks.length - 1]?.textContent ?? '';
    if (isFinalDay && part === 2 && !lastBlockText.includes('?')) continue;

    const contentBlocks =
      blocks.length > 1 && lastBlockText.includes('?') ? blocks.slice(0, -1) : blocks;

    const partCases: TestCase[] = [];

    // Pattern 1: Caption-Before-Pre Multi-Examples (e.g. AoC 2026/day/3)
    const captionGroups: Array<{
      caption: string;
      expected: string;
      confidence: 'high' | 'medium';
      pres: Element[];
    }> = [];

    let i = 0;
    while (i < contentBlocks.length) {
      const b = contentBlocks[i]!;
      const nxt = contentBlocks[i + 1];
      if (
        b.tagName.toLowerCase() === 'p' &&
        (b.textContent?.trim().endsWith(':') ?? false) &&
        nxt &&
        nxt.tagName.toLowerCase() === 'pre'
      ) {
        const pTxt = b.textContent?.trim() ?? '';
        const hi = extractInlineAnswerHighlights(b).filter(isPlausibleAnswerToken);
        let captionAns: string | null = null;
        let conf: 'high' | 'medium' = 'high';

        if (hi.length === 1 && hi[0]) {
          captionAns = hi[0];
        } else {
          const mWord = CAPTION_WORD_RE.exec(pTxt);
          if (mWord?.[1]) {
            const tok = mWord[1].toLowerCase();
            captionAns = ENG_NUMBERS[tok] ?? tok;
            conf = 'medium';
          }
        }

        if (captionAns !== null && !DIAGRAM_PREV_RE.test(pTxt)) {
          let j = i + 1;
          const pres: Element[] = [];
          while (j < contentBlocks.length && contentBlocks[j]?.tagName.toLowerCase() === 'pre') {
            pres.push(contentBlocks[j]!);
            j += 1;
          }
          captionGroups.push({ caption: pTxt, expected: captionAns, confidence: conf, pres });
          i = j;
          continue;
        }
      }
      i += 1;
    }

    let lastPreIdx = -1;
    for (let idx = 0; idx < contentBlocks.length; idx += 1) {
      if (contentBlocks[idx]?.tagName.toLowerCase() === 'pre') lastPreIdx = idx;
    }
    const postPreHighlights: string[] = [];
    if (lastPreIdx >= 0) {
      for (const b of contentBlocks.slice(lastPreIdx + 1)) {
        if (b.tagName.toLowerCase() === 'p') {
          postPreHighlights.push(
            ...extractInlineAnswerHighlights(b).filter(isPlausibleAnswerToken),
          );
        }
      }
    }

    if (captionGroups.length >= 2 && postPreHighlights.length === 0) {
      for (const grp of captionGroups) {
        for (const pr of grp.pres) {
          const inp = readPreInputText(pr);
          if (part === 1 && part1PrimaryInput === null) {
            part1PrimaryInput = inp;
          }
          partCases.push({
            id: '',
            part,
            label: '',
            input: inp,
            expectedAnswer: grp.expected,
            confidence: grp.confidence,
            source: 'caption-before-pre',
            contextSnippet: grp.caption.slice(0, 100),
          });
        }
      }
      partCases.forEach((c, idx) => {
        c.id = `p${part}-ex${idx + 1}`;
        c.label = `Часть ${part} · Пример #${idx + 1}`;
      });
      allCases.push(...partCases);
      continue;
    }

    // Pattern 2: Primary <pre> input + last answer highlight in prose after it
    const scoredPres: Array<{
      score: number;
      ord: number;
      blockIdx: number;
      el: Element;
    }> = [];
    let preOrd = 0;

    for (let idx = 0; idx < contentBlocks.length; idx += 1) {
      const b = contentBlocks[idx]!;
      if (b.tagName.toLowerCase() !== 'pre') continue;
      const prevEl = contentBlocks[idx - 1];
      const prev2El = contentBlocks[idx - 2];
      const nextEl = contentBlocks[idx + 1];
      const prevP = prevEl?.tagName.toLowerCase() === 'p' ? prevEl.textContent?.trim() ?? '' : '';
      const prev2P =
        prev2El?.tagName.toLowerCase() === 'p' ? prev2El.textContent?.trim() ?? '' : '';
      const nextP = nextEl?.tagName.toLowerCase() === 'p' ? nextEl.textContent?.trim() ?? '' : '';
      const score = scorePreAsInput(b, prevP, prev2P, nextP, preOrd);
      scoredPres.push({ score, ord: preOrd, blockIdx: idx, el: b });
      preOrd += 1;
    }

    const validPres = scoredPres.filter((item) => item.score > 0);
    validPres.sort((a, b) => b.score - a.score || a.ord - b.ord);
    const primaryPre = validPres[0] ?? null;

    if (primaryPre) {
      const primaryInput = readPreInputText(primaryPre.el);
      if (part === 1) {
        part1PrimaryInput = primaryInput;
      }

      const proseHighlights: Array<{ val: string; ctx: string }> = [];
      for (let idx = primaryPre.blockIdx + 1; idx < contentBlocks.length; idx += 1) {
        const b = contentBlocks[idx]!;
        if (b.tagName.toLowerCase() === 'p') {
          for (const val of extractInlineAnswerHighlights(b)) {
            if (isPlausibleAnswerToken(val)) {
              proseHighlights.push({ val, ctx: b.textContent?.trim() ?? '' });
            }
          }
        }
      }

      const chosen = proseHighlights[proseHighlights.length - 1];
      if (chosen) {
        partCases.push({
          id: '',
          part,
          label: '',
          input: primaryInput,
          expectedAnswer: chosen.val,
          confidence: 'high',
          source: 'pre+code-em',
          contextSnippet: chosen.ctx.slice(-120),
        });
      }
    }

    // Pattern 3: Part 2 reusing Part 1's primary example input
    if (part === 2 && !primaryPre && part1PrimaryInput !== null) {
      const artText = art.textContent ?? '';
      if (PART1_REUSE_RE.test(artText)) {
        const proseHighlights: Array<{ val: string; ctx: string }> = [];
        for (const b of contentBlocks) {
          if (b.tagName.toLowerCase() === 'p') {
            for (const val of extractInlineAnswerHighlights(b)) {
              if (isPlausibleAnswerToken(val)) {
                proseHighlights.push({ val, ctx: b.textContent?.trim() ?? '' });
              }
            }
          }
        }
        const chosen = proseHighlights[proseHighlights.length - 1];
        if (chosen) {
          partCases.push({
            id: '',
            part: 2,
            label: '',
            input: part1PrimaryInput,
            expectedAnswer: chosen.val,
            confidence: 'high',
            source: 'part1-reuse+code-em',
            contextSnippet: chosen.ctx.slice(-120),
          });
        }
      }
    }

    // Pattern 4: Inline primary example in <p> ("For example, ... <code>INPUT</code>")
    if (!primaryPre) {
      for (let idx = 0; idx < contentBlocks.length; idx += 1) {
        const b = contentBlocks[idx]!;
        if (b.tagName.toLowerCase() !== 'p') continue;
        const pTxt = b.textContent?.trim() ?? '';
        if (!/\b(for example|suppose)\b/i.test(pTxt)) continue;

        const codes = Array.from(b.querySelectorAll('code'))
          .map((c) => c.textContent?.trim() ?? '')
          .filter((c) => c.length >= 2 || /^\d+$/.test(c));
        const inlineInp = codes[codes.length - 1];
        if (!inlineInp) continue;

        let ansVal: string | null = null;
        let ctxSnip = '';
        for (let j = idx + 1; j < contentBlocks.length; j += 1) {
          const nb = contentBlocks[j]!;
          const nbTag = nb.tagName.toLowerCase();
          const nbTxt = nb.textContent?.trim() ?? '';
          if (
            nbTag === 'p' &&
            /\b(for example|here are (?:a few )?(?:more |the other )?examples)\b/i.test(nbTxt)
          ) {
            break;
          }
          if (nbTag === 'p') {
            const hi = extractInlineAnswerHighlights(nb).filter(isPlausibleAnswerToken);
            if (hi.length > 0) {
              ansVal = hi[hi.length - 1] ?? null;
              ctxSnip = nbTxt.slice(-120);
            }
          } else if (nbTag === 'pre') {
            const ems = Array.from(nb.querySelectorAll('em'));
            const lines = (nb.textContent ?? '')
              .split('\n')
              .map((ln) => ln.trim())
              .filter(Boolean);
            const lastEm = ems[ems.length - 1]?.textContent?.trim() ?? '';
            const lastLine = lines[lines.length - 1] ?? '';
            if (lastEm && lastLine && lastEm === lastLine && isPlausibleAnswerToken(lastLine)) {
              ansVal = lastLine;
              ctxSnip = `<pre> итог: ${lastLine}`;
            }
          }
        }

        if (ansVal !== null) {
          if (part === 1 && part1PrimaryInput === null) {
            part1PrimaryInput = inlineInp;
          }
          partCases.push({
            id: '',
            part,
            label: '',
            input: inlineInp,
            expectedAnswer: ansVal,
            confidence: 'high',
            source: 'inline-p-example',
            contextSnippet: ctxSnip || pTxt.slice(0, 100),
          });
        }
      }
    }

    // Pattern 5: Bullet-list micro-examples (<ul><li>...</li></ul>)
    for (let idx = 0; idx < contentBlocks.length; idx += 1) {
      const b = contentBlocks[idx]!;
      if (b.tagName.toLowerCase() !== 'ul') continue;
      const prevEl = contentBlocks[idx - 1];
      const prevP = prevEl?.tagName.toLowerCase() === 'p' ? prevEl.textContent?.trim() ?? '' : '';
      if (!UL_EXAMPLE_HEADER_RE.test(prevP)) continue;

      for (const li of Array.from(b.querySelectorAll('li'))) {
        const liTxt = li.textContent?.trim() ?? '';
        const allCodes = Array.from(li.querySelectorAll('code'))
          .map((c) => c.textContent?.trim() ?? '')
          .filter(Boolean);
        if (allCodes.length < 2) continue;

        const hi = extractInlineAnswerHighlights(li).filter(isPlausibleAnswerToken);
        if (hi.length > 0) {
          const expected = hi[hi.length - 1]!;
          const inpVal = allCodes[0]!;
          if (inpVal !== expected) {
            if (part === 1 && part1PrimaryInput === null) {
              part1PrimaryInput = inpVal;
            }
            partCases.push({
              id: '',
              part,
              label: '',
              input: inpVal,
              expectedAnswer: expected,
              confidence: 'high',
              source: 'ul-li+code-em',
              contextSnippet: liTxt.slice(0, 120),
            });
          }
        } else {
          for (const pair of extractLegacyLiCases(li)) {
            if (part === 1 && part1PrimaryInput === null) {
              part1PrimaryInput = pair.input;
            }
            partCases.push({
              id: '',
              part,
              label: '',
              input: pair.input,
              expectedAnswer: pair.expected,
              confidence: 'medium',
              source: 'ul-li-legacy',
              contextSnippet: liTxt.slice(0, 120),
            });
          }
        }
      }
    }

    partCases.forEach((c, idx) => {
      c.id = `p${part}-ex${idx + 1}`;
      c.label = `Часть ${part} · Пример #${idx + 1}`;
    });
    allCases.push(...partCases);
  }

  return {
    testCases: allCases,
    primaryExampleInput: part1PrimaryInput ?? allCases[0]?.input ?? null,
  };
}

function parseArticleFragment(html: string): Element {
  const parser = new DOMParser();
  const doc = parser.parseFromString(`<article class="day-desc">${html}</article>`, 'text/html');
  return doc.body.firstElementChild ?? doc.createElement('article');
}

export class DeterministicBriefPurifier implements IBriefPurifier {
  purify(snapshot: RawPuzzleSnapshot): PurifiedBrief {
    const parsedArticles = snapshot.parts.map((partSnap) => ({
      part: partSnap.part,
      heading: partSnap.heading,
      element: parseArticleFragment(partSnap.html),
    }));

    const parts: PurifiedPartBrief[] = [];
    let fullText = '';

    for (const { part, heading, element } of parsedArticles) {
      fullText += ` ${element.textContent ?? ''}`;
      const blocks = classifyArticleBlocks(
        element,
        part,
        snapshot.isFinalDay,
        snapshot.year,
        snapshot.day,
        snapshot.url,
      );
      const hiddenLoreBlocks = blocks.filter((b) => !b.keep).length;
      const isStoryEpilogue =
        blocks.length > 0 && blocks.every((b) => b.role === 'fluff-epilogue');
      const questionBlock = blocks.find((b) => b.role === 'question') ?? null;

      parts.push({
        part,
        heading,
        isStoryEpilogue,
        totalBlocks: blocks.length,
        hiddenLoreBlocks,
        items: groupPurifiedBlocks(blocks),
        questionBlock,
      });
    }

    const { testCases, primaryExampleInput } = extractTestCasesFromArticles(
      parsedArticles.map(({ part, element }) => ({ part, element })),
      snapshot.isFinalDay,
    );

    return {
      year: snapshot.year,
      day: snapshot.day,
      title: snapshot.title,
      parts,
      testCases,
      primaryExampleInput,
      expectsAsciiArt: ASCII_ART_HINT_RE.test(fullText),
    };
  }
}
