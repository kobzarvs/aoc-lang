import { PageMessageSchema } from '../domain/schemas';

const MISSING_RECEIVER_RE = /Could not establish connection|Receiving end does not exist/i;

export function isMissingReceiverError(err: unknown): boolean {
  const message = err instanceof Error ? err.message : String(err ?? '');
  return MISSING_RECEIVER_RE.test(message);
}

export function isAllowedAocTabUrl(url: string | undefined | null): boolean {
  if (!url) return false;
  try {
    const parsed = new URL(url);
    return parsed.protocol === 'https:' && parsed.hostname === 'adventofcode.com' && parsed.port === '';
  } catch {
    return false;
  }
}

export function isTrustedExtensionSender(
  senderId: string | undefined,
  runtimeId: string | undefined,
): boolean {
  return Boolean(runtimeId && senderId && senderId === runtimeId);
}

export function verifyPageMatchesPuzzle(
  pageYear: number | null,
  pageDay: number | null,
  expectedYear: number,
  expectedDay: number,
): { ok: true } | { ok: false; reason: string } {
  if (pageYear === expectedYear && pageDay === expectedDay) {
    return { ok: true };
  }
  const actualLabel =
    pageYear !== null && pageDay !== null
      ? `${pageYear}/day/${pageDay}`
      : pageYear !== null
        ? `${pageYear}`
        : 'неизвестная страница';
  return {
    ok: false,
    reason: `Страница Advent of Code сейчас открыта на ${actualLabel}, а не на ${expectedYear}/day/${expectedDay}. Обновите панель перед отправкой.`,
  };
}

export interface TabMessagingAdapter {
  sendMessage(tabId: number, payload: unknown): Promise<unknown>;
  injectContentScript?: (tabId: number) => Promise<void>;
}

/**
 * Ensures the AoC content script is reachable on `tabId` via an idempotent `AOC_PING` handshake.
 * Re-injects `content-scripts/aoc.js` ONLY when Chrome reports a missing receiver.
 */
export async function ensureAocReceiver(
  adapter: TabMessagingAdapter,
  tabId: number,
): Promise<void> {
  try {
    const resp = (await adapter.sendMessage(tabId, { type: 'AOC_PING' })) as
      | { ok?: boolean }
      | undefined;
    if (resp?.ok) return;
  } catch (err) {
    if (!isMissingReceiverError(err) || !adapter.injectContentScript) {
      throw err;
    }
    await adapter.injectContentScript(tabId);
    const pingAfter = (await adapter.sendMessage(tabId, { type: 'AOC_PING' })) as
      | { ok?: boolean }
      | undefined;
    if (!pingAfter?.ok) {
      throw new Error('Страница Advent of Code не отвечает после подключения скрипта');
    }
    return;
  }
  throw new Error('Страница Advent of Code не ответила на AOC_PING');
}

/**
 * Safe MV3 tab dispatch policy (А10):
 * - Validates payload against `PageMessageSchema` before dispatch.
 * - For non-idempotent `AOC_SUBMIT_ANSWER`: performs `AOC_PING` handshake first, then dispatches
 *   `AOC_SUBMIT_ANSWER` AT MOST ONCE with ZERO retry so AoC POST is never duplicated.
 * - For idempotent commands: re-injects and retries once ONLY on strict missing-receiver errors.
 */
export async function sendToAocTabWithPolicy(
  adapter: TabMessagingAdapter,
  tabId: number,
  rawPayload: unknown,
): Promise<unknown> {
  const parsed = PageMessageSchema.safeParse(rawPayload);
  if (!parsed.success) {
    const detail = parsed.error.issues[0]?.message ?? 'Некорректное сообщение для страницы AoC';
    throw new Error(detail);
  }
  const payload = parsed.data;

  if (payload.type === 'AOC_SUBMIT_ANSWER') {
    await ensureAocReceiver(adapter, tabId);
    try {
      return await adapter.sendMessage(tabId, payload);
    } catch {
      throw new Error(
        'Соединение со страницей Advent of Code прервалось после отправки ответа — повторная отправка заблокирована. Обновите страницу AoC, чтобы проверить результат.',
      );
    }
  }

  try {
    return await adapter.sendMessage(tabId, payload);
  } catch (firstErr) {
    if (isMissingReceiverError(firstErr) && adapter.injectContentScript) {
      await adapter.injectContentScript(tabId);
      return await adapter.sendMessage(tabId, payload);
    }
    throw firstErr;
  }
}
