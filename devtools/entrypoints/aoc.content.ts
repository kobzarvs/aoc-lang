import type { AnswerSubmitResult } from '@/core/domain/schemas';
import { PageMessageSchema } from '@/core/domain/schemas';
import {
  classifyAocSubmitResponse,
  DomPuzzleExtractor,
  extractAvailableDaysFromDocument,
  extractAvailableYearsFromDocument,
  resolveYearAndDay,
} from '@/core/extractor/domExtractor';
import {
  isTrustedExtensionSender,
  verifyPageMatchesPuzzle,
} from '@/core/messaging/mv3Policy';

const HIGHLIGHT_STYLE_ID = 'aoc-studio-highlight-style';
const HIGHLIGHT_CLASS = 'aoc-studio-source-highlight';

interface IsolatedWindowGuard extends Window {
  __AOC_STUDIO_CS_ACTIVE__?: boolean;
}

let submitInFlight = false;

function ensureHighlightStyle(): void {
  if (document.getElementById(HIGHLIGHT_STYLE_ID)) return;
  const style = document.createElement('style');
  style.id = HIGHLIGHT_STYLE_ID;
  style.textContent = `
    .${HIGHLIGHT_CLASS} {
      outline: 2px solid #ffd166 !important;
      outline-offset: 4px !important;
      background-color: rgba(255, 209, 102, 0.12) !important;
      border-radius: 4px !important;
      transition: outline-color 140ms ease, background-color 140ms ease;
    }
  `;
  (document.head ?? document.documentElement).appendChild(style);
}

function clearHighlight(): void {
  document.querySelectorAll(`.${HIGHLIGHT_CLASS}`).forEach((el) => {
    el.classList.remove(HIGHLIGHT_CLASS);
  });
}

function highlightBlock(blockId: string | null): void {
  clearHighlight();
  if (!blockId) return;
  ensureHighlightStyle();
  const safeId = blockId.replace(/[^a-zA-Z0-9_-]/g, '');
  const target = document.querySelector(`[data-aoc-block-id="${safeId}"]`);
  if (target) {
    target.classList.add(HIGHLIGHT_CLASS);
  }
}

function fillAnswerOnPage(
  year: number,
  day: number,
  part: 1 | 2,
  value: string,
): { ok: boolean; reason?: string } {
  const actual = resolveYearAndDay(document, window.location.href);
  const check = verifyPageMatchesPuzzle(actual.year, actual.day, year, day);
  if (!check.ok) {
    return check;
  }

  const forms = Array.from(document.querySelectorAll('main form'));
  for (const form of forms) {
    const input = form.querySelector<HTMLInputElement>('input[type="text"][name="answer"]');
    if (!input) continue;
    const levelRaw = form.querySelector<HTMLInputElement>('input[name="level"]')?.value;
    const formLevel = levelRaw === '2' ? 2 : 1;
    if (formLevel !== part) {
      return {
        ok: false,
        reason: `На странице открыта форма для Части ${formLevel}, а выбран ответ Части ${part}.`,
      };
    }
    input.value = value;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));
    input.scrollIntoView({ behavior: 'smooth', block: 'center' });
    input.focus();
    ensureHighlightStyle();
    input.classList.add(HIGHLIGHT_CLASS);
    window.setTimeout(() => input.classList.remove(HIGHLIGHT_CLASS), 1800);
    return { ok: true };
  }
  return { ok: false, reason: 'На странице нет активного поля ввода ответа.' };
}

async function submitAnswerOnPage(
  year: number,
  day: number,
  part: 1 | 2,
  value: string,
): Promise<AnswerSubmitResult> {
  if (submitInFlight) {
    return {
      ok: false,
      verdict: 'unknown',
      message: '',
      reason: 'Предыдущая отправка ответа ещё выполняется — дождитесь завершения.',
    };
  }

  const actual = resolveYearAndDay(document, window.location.href);
  const check = verifyPageMatchesPuzzle(actual.year, actual.day, year, day);
  if (!check.ok) {
    return {
      ok: false,
      verdict: 'unknown',
      message: '',
      reason: check.reason,
    };
  }

  const forms = Array.from(document.querySelectorAll('main form'));
  for (const form of forms) {
    const input = form.querySelector<HTMLInputElement>('input[type="text"][name="answer"]');
    if (!input) continue;
    const levelRaw = form.querySelector<HTMLInputElement>('input[name="level"]')?.value;
    const formLevel = levelRaw === '2' ? 2 : 1;
    if (formLevel !== part) {
      return {
        ok: false,
        verdict: 'unknown',
        message: '',
        reason: `На странице открыта форма для Части ${formLevel}, а выбрана Часть ${part}.`,
      };
    }

    input.value = value;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));

    const params = new URLSearchParams();
    for (const el of Array.from(form.querySelectorAll<HTMLInputElement>('input[name]'))) {
      const name = el.getAttribute('name');
      if (!name) continue;
      if ((el.type === 'checkbox' || el.type === 'radio') && !el.checked) continue;
      if (el.type === 'submit' || el.type === 'button') continue;
      params.set(name, el.value);
    }
    params.set('level', String(part));
    params.set('answer', value);

    const rawAction = form.getAttribute('action')?.trim();
    const targetUrl = rawAction
      ? new URL(rawAction, window.location.href)
      : new URL(`${window.location.pathname.replace(/\/+$/, '')}/answer`, window.location.origin);

    if (targetUrl.origin !== window.location.origin) {
      return {
        ok: false,
        verdict: 'unknown',
        message: '',
        reason: 'Недопустимый адрес отправки формы.',
      };
    }

    submitInFlight = true;
    try {
      const resp = await fetch(targetUrl.toString(), {
        method: 'POST',
        credentials: 'same-origin',
        headers: {
          'Content-Type': 'application/x-www-form-urlencoded',
        },
        body: params.toString(),
        signal: AbortSignal.timeout(15_000),
      });
      if (!resp.ok) {
        return {
          ok: false,
          verdict: 'unknown',
          message: '',
          reason: `HTTP ${resp.status}: не удалось отправить ответ на Advent of Code`,
        };
      }

      const html = await resp.text();
      const { verdict, message } = classifyAocSubmitResponse(html);
      return {
        ok: true,
        verdict,
        message,
      };
    } finally {
      submitInFlight = false;
    }
  }

  return {
    ok: false,
    verdict: 'unknown',
    message: '',
    reason: 'На странице нет активной формы отправки ответа.',
  };
}

export default defineContentScript({
  matches: ['https://adventofcode.com/*'],
  runAt: 'document_idle',
  main() {
    const win = window as IsolatedWindowGuard;
    if (win.__AOC_STUDIO_CS_ACTIVE__) {
      return;
    }
    win.__AOC_STUDIO_CS_ACTIVE__ = true;

    const extractor = new DomPuzzleExtractor();
    document.documentElement.setAttribute('data-aoc-studio-active', 'true');

    const extractNow = () => extractor.extract(document, window.location.href, true);

    // Initial stamp + notify any open DevTools panel
    const pushSnapshot = () => {
      try {
        const snapshot = extractNow();
        chrome.runtime
          .sendMessage({ type: 'AOC_SNAPSHOT_PUSH', snapshot })
          .catch(() => undefined);
      } catch {
        // Extension context may be invalidated on reload
      }
    };

    pushSnapshot();

    // Sync DevTools panel when browser restores an AoC page from bfcache (Back/Forward)
    window.addEventListener('pageshow', (event) => {
      if (event.persisted) {
        pushSnapshot();
      }
    });

    // Watch `<main>` (including nested countdown/unlock nodes) for live DOM changes
    const mainEl = document.querySelector('main');
    if (mainEl) {
      let timer: number | undefined;
      const observer = new MutationObserver(() => {
        window.clearTimeout(timer);
        timer = window.setTimeout(pushSnapshot, 250);
      });
      observer.observe(mainEl, { childList: true, subtree: true });
    }

    chrome.runtime.onMessage.addListener((rawMsg: unknown, sender, sendResponse) => {
      if (!isTrustedExtensionSender(sender.id, chrome.runtime.id)) return false;
      const parsed = PageMessageSchema.safeParse(rawMsg);
      if (!parsed.success) return false;

      const msg = parsed.data;
      if (msg.type === 'AOC_PING') {
        sendResponse({ ok: true, origin: window.location.origin });
        return false;
      }

      if (msg.type === 'AOC_GET_SNAPSHOT') {
        sendResponse({ ok: true, data: extractNow() });
        return false;
      }

      if (msg.type === 'AOC_HIGHLIGHT_BLOCK') {
        highlightBlock(msg.blockId);
        sendResponse({ ok: true });
        return false;
      }

      if (msg.type === 'AOC_FILL_ANSWER') {
        const res = fillAnswerOnPage(msg.year, msg.day, msg.part, msg.value);
        sendResponse({ ok: true, data: res });
        return false;
      }

      if (msg.type === 'AOC_SUBMIT_ANSWER') {
        submitAnswerOnPage(msg.year, msg.day, msg.part, msg.value)
          .then((res) => {
            sendResponse({ ok: true, data: res });
            if (res.ok && (res.verdict === 'correct' || res.verdict === 'already-solved')) {
              window.setTimeout(() => {
                window.location.reload();
              }, 160);
            }
          })
          .catch((err) => {
            sendResponse({
              ok: false,
              error: err instanceof Error ? err.message : 'Ошибка отправки ответа',
            });
          });
        return true;
      }

      if (msg.type === 'AOC_FETCH_AVAILABLE_YEARS') {
        const direct = extractAvailableYearsFromDocument(document);
        if (direct.hasEventsList) {
          sendResponse({ ok: true, data: direct });
          return false;
        }

        fetch('/events', { credentials: 'same-origin', signal: AbortSignal.timeout(15_000) })
          .then(async (resp) => {
            if (!resp.ok) {
              throw new Error(`HTTP ${resp.status}: не удалось загрузить список лет AoC`);
            }
            const html = await resp.text();
            const doc = new DOMParser().parseFromString(html, 'text/html');
            const parsedEvents = extractAvailableYearsFromDocument(doc);
            sendResponse({ ok: true, data: parsedEvents });
          })
          .catch((err) => {
            sendResponse({
              ok: false,
              error: err instanceof Error ? err.message : 'Ошибка загрузки списка лет AoC',
            });
          });
        return true;
      }

      if (msg.type === 'AOC_FETCH_AVAILABLE_DAYS') {
        const currentSnap = extractNow();
        if (currentSnap.isCalendarPage && currentSnap.year === msg.year) {
          sendResponse({
            ok: true,
            data: { hasCalendar: true, days: currentSnap.calendarDays ?? [] },
          });
          return false;
        }

        const calendarUrl = `/${msg.year}`;
        fetch(calendarUrl, { credentials: 'same-origin', signal: AbortSignal.timeout(15_000) })
          .then(async (resp) => {
            if (!resp.ok) {
              throw new Error(`HTTP ${resp.status}: не удалось загрузить календарь ${msg.year}`);
            }
            const html = await resp.text();
            const doc = new DOMParser().parseFromString(html, 'text/html');
            const parsedCalendar = extractAvailableDaysFromDocument(doc, msg.year);
            sendResponse({ ok: true, data: parsedCalendar });
          })
          .catch((err) => {
            sendResponse({
              ok: false,
              error: err instanceof Error ? err.message : 'Ошибка загрузки календаря AoC',
            });
          });
        return true;
      }

      if (msg.type === 'AOC_FETCH_INPUT') {
        const inputUrl = `/${msg.year}/day/${msg.day}/input`;
        fetch(inputUrl, { credentials: 'same-origin', signal: AbortSignal.timeout(15_000) })
          .then(async (resp) => {
            if (!resp.ok) {
              throw new Error(`HTTP ${resp.status}: войдите в аккаунт Advent of Code`);
            }
            const text = await resp.text();
            sendResponse({ ok: true, data: text });
          })
          .catch((err) => {
            sendResponse({
              ok: false,
              error: err instanceof Error ? err.message : 'Ошибка загрузки input',
            });
          });
        return true;
      }

      return false;
    });
  },
});
