import type {
  AnswerSubmitVerdict,
  AvailableDay,
  AvailableDaysFetchResult,
  AvailableYear,
  AvailableYearsFetchResult,
  PuzzleStarState,
  RawPartSnapshot,
  RawPuzzleSnapshot,
} from '../domain/schemas';
import type { IPuzzleExtractor } from '../ports';

const URL_DAY_RE = /^\/(\d{4})(?:\/day\/(\d{1,2}))?(?:\/|$)/;
const CALENDAR_HREF_DAY_RE = /^(?:https?:\/\/adventofcode\.com)?\/?(?:(\d{4})\/)?day\/(\d{1,2})(?:\/|$)/i;
const CALENDAR_CLASS_DAY_RE = /\bcalendar-day(\d{1,2})\b/;
const EVENT_HREF_YEAR_RE = /^(?:https?:\/\/adventofcode\.com)?\/(\d{4})\/?$/i;
const EVENT_ROOT_HREF_RE = /^(?:https?:\/\/adventofcode\.com)?\/$/i;
const EVENT_TEXT_YEAR_RE = /^\[?(\d{4})\]?$/;
const SOLVED_ANSWER_RE = /^Your puzzle answer was\s+/i;
const TITLE_DECORATION_RE = /^---\s*Day\s+\d+:\s*(.+?)\s*---$/i;

export function getMaxDaysForYear(year: number | null): 12 | 25 {
  return year !== null && year >= 2025 ? 12 : 25;
}

export function getMaxStarsForYear(year: number | null): 24 | 50 {
  return getMaxDaysForYear(year) === 12 ? 24 : 50;
}

export function extractAvailableYearsFromDocument(doc: Document): AvailableYearsFetchResult {
  const rows = Array.from(doc.querySelectorAll('.eventlist-event'));
  if (rows.length === 0) {
    return { hasEventsList: false, years: [] };
  }

  const byYear = new Map<number, AvailableYear>();
  for (const row of rows) {
    const anchor = row.querySelector('a[href]');
    if (!anchor) continue;
    const href = (anchor.getAttribute('href') ?? '').trim();
    const hrefMatch = EVENT_HREF_YEAR_RE.exec(href);
    let rawYear: string | undefined = hrefMatch?.[1];
    // On adventofcode.com/events, the current active year links to "/" with text "[2026]".
    if (!rawYear && EVENT_ROOT_HREF_RE.test(href)) {
      const textMatch = EVENT_TEXT_YEAR_RE.exec(anchor.textContent?.trim() ?? '');
      rawYear = textMatch?.[1];
    }
    if (!rawYear) continue;
    const year = Number.parseInt(rawYear, 10);
    if (!Number.isInteger(year) || year < 2015 || year > 2100) continue;

    const starText = row.querySelector('.star-count')?.textContent?.trim() ?? '';
    const starMatch = /^(\d+)\*?$/.exec(starText);
    const stars = starMatch?.[1] ? Number.parseInt(starMatch[1], 10) : null;
    const maxDays = getMaxDaysForYear(year);
    const maxStars = getMaxStarsForYear(year);

    byYear.set(year, {
      year,
      maxDays,
      maxStars,
      stars: stars !== null && Number.isFinite(stars) ? Math.min(maxStars, stars) : null,
    });
  }

  const years = Array.from(byYear.values()).sort((a, b) => b.year - a.year);
  return { hasEventsList: years.length > 0, years };
}

export function computeFallbackAvailableYears(
  currentYear: number | null = null,
  nowMs: number = Date.now(),
): AvailableYear[] {
  // New AoC event starts December 1st EST (UTC-5); before December, latest finished event is estYear - 1.
  const estNow = new Date(nowMs - 5 * 60 * 60 * 1000);
  const estYear = estNow.getUTCFullYear();
  const estMonth = estNow.getUTCMonth() + 1;
  let latestYear = estMonth === 12 ? estYear : estYear - 1;
  if (currentYear !== null && Number.isInteger(currentYear) && currentYear >= 2015 && currentYear <= 2100) {
    latestYear = Math.max(latestYear, currentYear);
  }
  latestYear = Math.max(2015, latestYear);

  const years: AvailableYear[] = [];
  for (let y = latestYear; y >= 2015; y -= 1) {
    years.push({
      year: y,
      maxDays: getMaxDaysForYear(y),
      maxStars: getMaxStarsForYear(y),
      stars: null,
    });
  }
  return years;
}

export function extractAvailableDaysFromDocument(
  doc: Document,
  year: number | null,
): AvailableDaysFetchResult {
  const calendar = doc.querySelector('pre.calendar');
  if (!calendar) {
    return { hasCalendar: false, days: [] };
  }

  let effectiveYear = year;
  if (effectiveYear === null) {
    const headerYearText = doc.querySelector('header h1.title-event a')?.textContent?.trim() ?? '';
    const headerMatch = /^(\d{4})$/.exec(headerYearText);
    if (headerMatch?.[1]) {
      const parsedYear = Number.parseInt(headerMatch[1], 10);
      if (Number.isInteger(parsedYear) && parsedYear >= 2015 && parsedYear <= 2100) {
        effectiveYear = parsedYear;
      }
    }
  }

  const maxDays = getMaxDaysForYear(effectiveYear);
  const byDay = new Map<number, AvailableDay>();

  for (const anchor of Array.from(calendar.querySelectorAll('a'))) {
    if (
      anchor.classList.contains('calendar-locked') ||
      anchor.getAttribute('aria-disabled') === 'true'
    ) {
      continue;
    }

    let dayNum: number | null = null;
    if (anchor.hasAttribute('href')) {
      const href = (anchor.getAttribute('href') ?? '').trim();
      const match = CALENDAR_HREF_DAY_RE.exec(href);
      if (!match) continue;
      if (match[1] && effectiveYear !== null && Number.parseInt(match[1], 10) !== effectiveYear) {
        continue;
      }
      dayNum = Number.parseInt(match[2] ?? '', 10);
    } else {
      const classMatch = CALENDAR_CLASS_DAY_RE.exec(anchor.className);
      if (!classMatch) continue;
      dayNum = Number.parseInt(classMatch[1] ?? '', 10);
    }

    if (dayNum === null || !Number.isFinite(dayNum) || dayNum < 1 || dayNum > maxDays) {
      continue;
    }

    const ariaLabel = anchor.getAttribute('aria-label') ?? '';
    let stars: PuzzleStarState = 0;
    if (anchor.classList.contains('calendar-verycomplete') || /\btwo stars\b/i.test(ariaLabel)) {
      stars = 2;
    } else if (anchor.classList.contains('calendar-complete') || /\bone star\b/i.test(ariaLabel)) {
      stars = 1;
    }

    const prev = byDay.get(dayNum);
    if (!prev || stars > prev.stars) {
      byDay.set(dayNum, { day: dayNum, stars });
    }
  }

  const days = Array.from(byDay.values()).sort((a, b) => a.day - b.day);
  return { hasCalendar: true, days };
}

export function computeFallbackAvailableDays(
  year: number,
  currentDay: number | null,
  currentStars: PuzzleStarState = 0,
  nowMs: number = Date.now(),
): AvailableDay[] {
  const maxDays = getMaxDaysForYear(year);
  // Advent of Code puzzles unlock at 00:00 EST (UTC-5) in December.
  const estNow = new Date(nowMs - 5 * 60 * 60 * 1000);
  const estYear = estNow.getUTCFullYear();
  const estMonth = estNow.getUTCMonth() + 1;
  const estDay = estNow.getUTCDate();

  let maxUnlocked = 0;
  if (year < estYear) {
    maxUnlocked = maxDays;
  } else if (year === estYear && estMonth === 12) {
    maxUnlocked = Math.min(maxDays, estDay);
  }

  if (
    currentDay !== null &&
    Number.isInteger(currentDay) &&
    currentDay >= 1 &&
    currentDay <= maxDays
  ) {
    maxUnlocked = Math.max(maxUnlocked, currentDay);
  }

  const days: AvailableDay[] = [];
  for (let d = 1; d <= maxUnlocked; d += 1) {
    days.push({
      day: d,
      stars: d === currentDay ? currentStars : 0,
    });
  }
  return days;
}

export function classifyAocSubmitResponse(html: string): {
  verdict: AnswerSubmitVerdict;
  message: string;
} {
  const parser = new DOMParser();
  const doc = parser.parseFromString(html, 'text/html');
  const articleEl = doc.querySelector('main article') ?? doc.querySelector('main');
  const rawText = (articleEl?.textContent ?? html).replace(/\s+/g, ' ').trim();
  // Trim trailing "[Return to Day X]" / "[Continue to Part Two]" links for cleaner toast/badge text
  const message = rawText.replace(/\s*\[(?:Return to Day \d+|Continue to Part Two)\]\s*/gi, '').trim();

  if (/That's the right answer/i.test(message)) {
    return { verdict: 'correct', message };
  }
  if (/your answer is too high/i.test(message)) {
    return { verdict: 'too-high', message };
  }
  if (/your answer is too low/i.test(message)) {
    return { verdict: 'too-low', message };
  }
  if (/That's not the right answer/i.test(message)) {
    return { verdict: 'wrong', message };
  }
  if (/gave an answer too recently/i.test(message)) {
    return { verdict: 'cooldown', message };
  }
  if (/don't seem to be solving the right level|already complete/i.test(message)) {
    return { verdict: 'already-solved', message };
  }
  return { verdict: 'unknown', message };
}

function fnv1aHash(input: string): string {
  let hash = 0x811c9dc5;
  for (let i = 0; i < input.length; i += 1) {
    hash ^= input.charCodeAt(i);
    hash = Math.imul(hash, 0x01000193);
  }
  return (hash >>> 0).toString(16).padStart(8, '0');
}

export function resolveYearAndDay(doc: Document, url: string): { year: number | null; day: number | null } {
  let pathname = '/';
  try {
    pathname = new URL(url, 'https://adventofcode.com').pathname;
  } catch {
    pathname = url;
  }

  const m = URL_DAY_RE.exec(pathname);
  if (m) {
    const parsedYear = Number.parseInt(m[1] ?? '', 10);
    const year =
      Number.isInteger(parsedYear) && parsedYear >= 2015 && parsedYear <= 2100 ? parsedYear : null;
    const parsedDay = m[2] ? Number.parseInt(m[2], 10) : null;
    const maxDays = getMaxDaysForYear(year);
    const day =
      year !== null &&
      parsedDay !== null &&
      Number.isInteger(parsedDay) &&
      parsedDay >= 1 &&
      parsedDay <= maxDays
        ? parsedDay
        : null;
    return { year, day };
  }

  // Root `/` renders the active year without redirecting pathname.
  // Always read `header h1.title-event a` (immune to randomized `.title-event-wrap` syntax).
  const headerYearText = doc.querySelector('header h1.title-event a')?.textContent?.trim() ?? '';
  const headerYearMatch = /^(\d{4})$/.exec(headerYearText);
  if (headerYearMatch) {
    const parsedYear = Number.parseInt(headerYearMatch[1] ?? '', 10);
    const year =
      Number.isInteger(parsedYear) && parsedYear >= 2015 && parsedYear <= 2100 ? parsedYear : null;
    return { year, day: null };
  }

  return { year: null, day: null };
}

function extractUserIdentity(doc: Document): { userLabel: string | null; userHash: string } {
  const userEl = doc.querySelector('header .user');
  if (!userEl) {
    return { userLabel: null, userHash: 'anon' };
  }
  const clone = userEl.cloneNode(true) as Element;
  clone.querySelectorAll('.star-count, .supporter-badge').forEach((el) => el.remove());
  const label = clone.textContent?.trim() || null;
  return {
    userLabel: label,
    userHash: label ? fnv1aHash(label) : 'auth',
  };
}

function detectActiveSubmitLevel(doc: Document): 1 | 2 | null {
  const forms = Array.from(doc.querySelectorAll('main form'));
  for (const form of forms) {
    // Final-day 2* pages retain a victory replay form with <input type="hidden" name="answer" value="0">
    // and NO text input. Require an actual visible text answer field!
    const textInput = form.querySelector('input[type="text"][name="answer"]');
    if (!textInput) continue;
    const levelRaw = form.querySelector('input[name="level"]')?.getAttribute('value');
    if (levelRaw === '2') return 2;
    return 1;
  }
  return null;
}

function detectSolvedAnswers(doc: Document): { part1: string | null; part2: string | null } {
  const answers: string[] = [];
  const paragraphs = Array.from(doc.querySelectorAll('main > p'));
  for (const p of paragraphs) {
    const txt = p.textContent?.trim() ?? '';
    if (!SOLVED_ANSWER_RE.test(txt)) continue;
    const code = p.querySelector('code')?.textContent?.trim();
    if (code) answers.push(code);
  }
  return {
    part1: answers[0] ?? null,
    part2: answers[1] ?? null,
  };
}

function detectStars(
  doc: Document,
  solvedAnswers: { part1: string | null; part2: string | null },
  activeSubmitLevel: 1 | 2 | null,
  isFinalDay: boolean,
  articleCount: number,
): PuzzleStarState {
  const successText = Array.from(doc.querySelectorAll('main p.day-success'))
    .map((p) => p.textContent ?? '')
    .join(' ');
  if (/Both parts of this puzzle are complete|two gold stars/i.test(successText)) {
    return 2;
  }
  if (solvedAnswers.part2 !== null) {
    return 2;
  }
  if (
    /first half of this puzzle is complete|one gold star/i.test(successText) ||
    solvedAnswers.part1 !== null ||
    activeSubmitLevel === 2 ||
    (articleCount >= 2 && !isFinalDay)
  ) {
    return 1;
  }
  return 0;
}

export class DomPuzzleExtractor implements IPuzzleExtractor {
  extract(doc: Document, url: string, stampDom = false): RawPuzzleSnapshot {
    const { year, day } = resolveYearAndDay(doc, url);
    const maxDays: 12 | 25 = getMaxDaysForYear(year);
    const isFinalDay = day !== null && day === maxDays;

    const { userLabel, userHash } = extractUserIdentity(doc);
    const articles = Array.from(doc.querySelectorAll('main article.day-desc'));
    const isPuzzlePage = day !== null && articles.length > 0;
    const calendarResult = extractAvailableDaysFromDocument(doc, year);
    const isCalendarPage = !isPuzzlePage && calendarResult.hasCalendar;

    const parts: RawPartSnapshot[] = [];
    let title = day !== null ? `Day ${day}` : 'Advent of Code';

    articles.slice(0, 2).forEach((article, idx) => {
      const partNum: 1 | 2 = idx === 0 ? 1 : 2;
      const h2 = article.querySelector('h2');
      const heading = h2?.textContent?.trim() ?? (partNum === 1 ? `--- Day ${day ?? '?'} ---` : '--- Part Two ---');

      if (partNum === 1) {
        const tm = TITLE_DECORATION_RE.exec(heading);
        if (tm?.[1]) {
          title = tm[1].trim();
        } else if (heading) {
          title = heading.replace(/^---\s*|\s*---$/g, '').trim();
        }
      }

      if (stampDom) {
        let blockIdx = 0;
        for (const child of Array.from(article.children)) {
          const tag = child.tagName.toLowerCase();
          if (tag === 'h2') continue;
          if ((child.textContent?.trim() ?? '') === '') continue;
          child.setAttribute(
            'data-aoc-block-id',
            `${year ?? 0}-${day ?? 0}-p${partNum}-b${blockIdx}`,
          );
          blockIdx += 1;
        }
      }

      parts.push({
        part: partNum,
        heading,
        html: article.innerHTML,
      });
    });

    const solvedAnswers = detectSolvedAnswers(doc);
    const activeSubmitLevel = detectActiveSubmitLevel(doc);
    const stars = detectStars(doc, solvedAnswers, activeSubmitLevel, isFinalDay, parts.length);
    const hasInputLink =
      doc.querySelector('main a[href$="/input"], main a[href="input"]') !== null ||
      Array.from(doc.querySelectorAll('main a')).some((a) =>
        /\/?\d+\/input$/.test(a.getAttribute('href') ?? ''),
      );

    return {
      url,
      isPuzzlePage,
      isCalendarPage,
      year,
      day,
      maxDays,
      isFinalDay,
      title,
      userLabel,
      userHash,
      stars,
      solvedAnswers,
      activeSubmitLevel,
      hasInputLink,
      parts,
      calendarDays: isCalendarPage ? calendarResult.days : undefined,
    };
  }
}
