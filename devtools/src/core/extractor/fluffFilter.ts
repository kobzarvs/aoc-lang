import type { ArticleBlock, BlockRole, PurifiedBriefItem } from '../domain/schemas';
import { sanitizePuzzleHtml } from './htmlSanitizer';

const SPEC_KEYWORDS_RE =
  /\b(your puzzle input|puzzle input|for example|for instance|suppose|consider|in this example|in the above example|example above|same example|here are|specifically|in summary|in total|be careful|note that|ignore|ignored|instead|whenever|each time|once a|repeating|initially|set to zero|input|output|program|instruction|opcode|operand|register|pointer|halt|halts|grid|two-dimensional|unit|units|row|rows|column|columns|diagonal|horizontal|vertical|adjacent|position|positions|coordinate|tile|tiles|left and right|up and down|clockwise|counterclockwise|character|characters|digit|digits|letter|letters|string|line|lines|list|lists|sequence|sequences|buffer|stream|number|numbers|value|values|integer|precedence|evaluate|evaluated|operator|operators|sum|add|adding|addition|subtract|subtraction|multiply|multiplying|multiplication|product|divide|division|modulo|XOR|bitwise|count|counters|total|distance|speed|velocity|time|second|seconds|millisecond|milliseconds|millimeter|millimeters|score|similarity|rank|strength|bid|winnings|complexity|complexities|safety factor|marker|packet|pair|pairs|group|groups|connected|undirected|directional|shortest|farthest|minimum|maximum|fewest|most|least|rearrange|rearranged|rotated|flipped|stack|overlap|overlapping|circular|wrap|wrapping|removed|split|splits|splitter|splitters|particle|timelines|joltage|square|squares|vertex|vertices|corner|corners|polygon|area|perimeter|range|ranges)\b/gi;

const STAR_META_RE =
  /(Collect stars by (?:helping Santa solve|solving) puzzles|To save Christmas, .*by December (?:12th|25th)|restore snow operations, you need to check all .* by December 25th|should be able to collect all .* by December 25th)/i;

const STORY_TONE_RE =
  /\b(Elves|Elf|Historians|Historian|Santa|North Pole|Christmas|sleigh|reindeer|ferry|island|waterfall|camel|airship|trebuchet|bathroom|snowman|cavern|shed|escalator|forklift|teleporter|cephalopods|submarine|forest|fog)\b/;

const FLAVOR_CODE_RE = /^(?:Error \d+|0H-N0)$/;

function hasStarEm(el: Element): boolean {
  return el.querySelector('em.star') !== null;
}

function collectEasterEggs(el: Element): Array<{ text: string; title: string }> {
  const eggs: Array<{ text: string; title: string }> = [];
  for (const span of Array.from(el.querySelectorAll('span[title]'))) {
    const title = span.getAttribute('title')?.trim();
    const text = span.textContent?.trim() ?? '';
    if (title) {
      eggs.push({ text, title });
    }
  }
  return eggs;
}

export function getNonEmptyArticleChildren(article: Element): Element[] {
  // Pre-filter empty elements (eliminates Blink's HTML5 empty <p></p> quirk on AoC 2024/day/4)
  return Array.from(article.children).filter((el) => {
    const tag = el.tagName.toLowerCase();
    if (tag === 'h2') return false;
    return (el.textContent?.trim() ?? '') !== '';
  });
}

function normalizeBlockTag(tagName: string): 'p' | 'pre' | 'ul' | 'ol' {
  const t = tagName.toLowerCase();
  if (t === 'pre' || t === 'ul' || t === 'ol') return t;
  return 'p';
}

export function classifyArticleBlocks(
  article: Element,
  part: 1 | 2,
  isFinalDay: boolean,
  year: number | null = null,
  day: number | null = null,
  baseUrl?: string,
): ArticleBlock[] {
  const rawBlocks = getNonEmptyArticleChildren(article);
  if (rawBlocks.length === 0) return [];

  const idPrefix = `${year ?? 0}-${day ?? 0}-p${part}-b`;
  const lastBlock = rawBlocks[rawBlocks.length - 1];
  const lastText = lastBlock?.textContent?.trim() ?? '';
  const hasFinalQuestion = lastText.includes('?') && !(isFinalDay && part === 2);

  if (isFinalDay && part === 2 && !hasFinalQuestion) {
    return rawBlocks.map((el, idx) => {
      const tag = normalizeBlockTag(el.tagName);
      return {
        id: `${idPrefix}${idx}`,
        idx,
        tag,
        html: sanitizePuzzleHtml(el.innerHTML, {
          stripOuterCode: tag === 'pre',
          baseUrl,
        }),
        text: el.textContent?.trim() ?? '',
        role: 'fluff-epilogue' as const,
        keep: false,
        easterEggs: collectEasterEggs(el),
      };
    });
  }

  const results: ArticleBlock[] = [];
  let seenSpecAnchor = false;

  for (let i = 0; i < rawBlocks.length; i += 1) {
    const el = rawBlocks[i]!;
    const tag = normalizeBlockTag(el.tagName);
    const txt = el.textContent?.trim() ?? '';
    const isLast = i === rawBlocks.length - 1;
    const base = {
      id: `${idPrefix}${i}`,
      idx: i,
      tag,
      html: sanitizePuzzleHtml(el.innerHTML, {
        stripOuterCode: tag === 'pre',
        baseUrl,
      }),
      text: txt,
      easterEggs: collectEasterEggs(el),
    };

    // 1. Star-meta boilerplate
    if (STAR_META_RE.test(txt) || (hasStarEm(el) && !txt.toLowerCase().includes('puzzle input'))) {
      results.push({ ...base, role: 'fluff-meta', keep: false });
      continue;
    }

    // 2. Final question paragraph
    if (isLast && txt.includes('?')) {
      seenSpecAnchor = true;
      results.push({ ...base, role: 'question', keep: true });
      continue;
    }

    // 3. Always keep <pre>, <ul>, <ol>
    if (tag === 'pre' || tag === 'ul' || tag === 'ol') {
      seenSpecAnchor = true;
      results.push({ ...base, role: 'example-or-list', keep: true });
      continue;
    }

    // 4. Paragraph (<p>) analysis
    const codes = Array.from(el.querySelectorAll('code'));
    const hasPuzzleInput = txt.toLowerCase().includes('puzzle input');
    const specMatches = txt.match(SPEC_KEYWORDS_RE) ?? [];
    const distinctSpec = new Set(specMatches.map((s) => s.toLowerCase()));
    const txtWithoutYears = txt.replace(/\b(?:19|20)\d{2}\b/g, '');
    const hasDigits = /\b\d+\b/.test(txtWithoutYears);
    const startsWithQuote = txt.startsWith('"');

    const endsColon = txt.endsWith(':');
    const nextEl = rawBlocks[i + 1];
    let colonToSpec = false;
    if (endsColon && nextEl) {
      const nextTxt = nextEl.textContent?.trim() ?? '';
      if (!hasStarEm(nextEl) && !nextTxt.startsWith('"')) {
        colonToSpec = true;
      }
    }

    if (hasPuzzleInput) {
      seenSpecAnchor = true;
      results.push({ ...base, role: 'input-anchor', keep: true });
      continue;
    }

    if (colonToSpec) {
      seenSpecAnchor = true;
      results.push({ ...base, role: 'rule-intro', keep: true });
      continue;
    }

    let nonFlavorCode = false;
    if (codes.length > 0) {
      if (seenSpecAnchor || codes.length >= 2 || distinctSpec.size >= 2) {
        nonFlavorCode = true;
      } else {
        const codeTexts = codes.map((c) => c.textContent?.trim() ?? '');
        if (!codeTexts.every((ct) => FLAVOR_CODE_RE.test(ct))) {
          nonFlavorCode = true;
        }
      }
    }

    if (nonFlavorCode) {
      seenSpecAnchor = true;
      results.push({ ...base, role: 'rule', keep: true });
      continue;
    }

    const hasRuleQuestion =
      txt.includes('?') && txt.length >= 90 && !startsWithQuote && distinctSpec.size >= 2;
    if (hasRuleQuestion) {
      seenSpecAnchor = true;
      results.push({ ...base, role: 'rule', keep: true });
      continue;
    }

    const threshold = part === 2 && i >= 1 ? 2 : 3;
    if (!seenSpecAnchor) {
      if (distinctSpec.size >= threshold && !startsWithQuote) {
        seenSpecAnchor = true;
        results.push({ ...base, role: 'rule', keep: true });
      } else {
        results.push({ ...base, role: 'fluff-preamble', keep: false });
      }
    } else if (
      distinctSpec.size === 0 &&
      !hasDigits &&
      (startsWithQuote || STORY_TONE_RE.test(txt) || txt.length < 120)
    ) {
      results.push({ ...base, role: 'fluff-aside', keep: false });
    } else if (
      startsWithQuote &&
      txt.includes('You disconnect the call') &&
      distinctSpec.size <= 1
    ) {
      results.push({ ...base, role: 'fluff-aside', keep: false });
    } else {
      results.push({ ...base, role: 'rule', keep: true });
    }
  }

  return results;
}

export function groupPurifiedBlocks(blocks: ArticleBlock[]): PurifiedBriefItem[] {
  const items: PurifiedBriefItem[] = [];
  let currentLore: ArticleBlock[] = [];

  const flushLore = () => {
    if (currentLore.length === 0) return;
    const first = currentLore[0]!;
    items.push({
      kind: 'lore-group',
      id: `lore-${first.id}`,
      role: first.role as BlockRole,
      blocks: currentLore,
    });
    currentLore = [];
  };

  for (const block of blocks) {
    if (block.keep) {
      flushLore();
      items.push({ kind: 'block', block });
    } else {
      currentLore.push(block);
    }
  }
  flushLore();

  return items;
}
