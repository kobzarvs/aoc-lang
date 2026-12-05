export default defineBackground(() => {
  const panelPorts = new Map<number, chrome.runtime.Port>();

  chrome.runtime.onConnect.addListener((port) => {
    if (port.name !== 'aoc-studio-panel') return;
    let boundTabId: number | null = null;

    port.onMessage.addListener((msg: unknown) => {
      if (
        msg &&
        typeof msg === 'object' &&
        (msg as { type?: string }).type === 'PANEL_INIT' &&
        typeof (msg as { tabId?: unknown }).tabId === 'number'
      ) {
        boundTabId = (msg as { tabId: number }).tabId;
        panelPorts.set(boundTabId, port);
      }
    });

    port.onDisconnect.addListener(() => {
      if (boundTabId !== null && panelPorts.get(boundTabId) === port) {
        panelPorts.delete(boundTabId);
      }
    });
  });

  async function sendToAocTab(tabId: number, payload: unknown): Promise<unknown> {
    try {
      return await chrome.tabs.sendMessage(tabId, payload);
    } catch (firstErr) {
      // After clicking Reload on chrome://extensions, existing AoC tabs lose their content script;
      // re-inject `content-scripts/aoc.js` on demand so the user does not even have to refresh the tab.
      if (chrome.scripting?.executeScript) {
        try {
          await chrome.scripting.executeScript({
            target: { tabId },
            files: ['content-scripts/aoc.js'],
          });
          return await chrome.tabs.sendMessage(tabId, payload);
        } catch {
          // Fall through to original error
        }
      }
      throw firstErr;
    }
  }

  chrome.runtime.onMessage.addListener((message: unknown, sender, sendResponse) => {
    if (!message || typeof message !== 'object') return false;
    const msg = message as Record<string, unknown>;

    // 1. Strict DevTools Gatekeeper check: ping content script on inspected tab
    if (msg.type === 'AOC_TAB_CHECK' && typeof msg.tabId === 'number') {
      sendToAocTab(msg.tabId, { type: 'AOC_PING' })
        .then((resp) => {
          sendResponse({ isAoc: Boolean((resp as { ok?: boolean } | undefined)?.ok) });
        })
        .catch(() => {
          sendResponse({ isAoc: false });
        });
      return true;
    }

    // 2. Relay Panel -> Content Script RPC
    if (msg.type === 'PANEL_RELAY' && typeof msg.tabId === 'number' && msg.payload) {
      sendToAocTab(msg.tabId, msg.payload)
        .then((resp) => {
          sendResponse(resp ?? { ok: false, error: 'Пустой ответ от страницы AoC' });
        })
        .catch((err) => {
          sendResponse({
            ok: false,
            error: err instanceof Error ? err.message : 'Вкладка AoC недоступна',
          });
        });
      return true;
    }

    // 3. Push live snapshot updates from Content Script -> open DevTools Panel
    if (msg.type === 'AOC_SNAPSHOT_PUSH' && sender.tab?.id !== undefined) {
      const targetPort = panelPorts.get(sender.tab.id);
      if (targetPort) {
        try {
          targetPort.postMessage({
            type: 'AOC_SNAPSHOT_UPDATED',
            snapshot: msg.snapshot,
          });
        } catch {
          panelPorts.delete(sender.tab.id);
        }
      }
      sendResponse({ ok: true });
      return false;
    }

    // 4. Navigate inspected AoC tab to a chosen year/day puzzle page
    if (
      msg.type === 'PANEL_NAVIGATE_DAY' &&
      typeof msg.tabId === 'number' &&
      typeof msg.year === 'number' &&
      typeof msg.day === 'number'
    ) {
      const year = msg.year;
      const day = msg.day;
      const maxDays = year >= 2025 ? 12 : 25;
      if (
        !Number.isInteger(year) ||
        year < 2015 ||
        year > 2100 ||
        !Number.isInteger(day) ||
        day < 1 ||
        day > maxDays
      ) {
        sendResponse({ ok: false, error: 'Некорректные год или день Advent of Code' });
        return false;
      }

      const url = `https://adventofcode.com/${year}/day/${day}`;
      chrome.tabs
        .update(msg.tabId, { url })
        .then(() => {
          sendResponse({ ok: true, data: { url } });
        })
        .catch((err) => {
          sendResponse({
            ok: false,
            error: err instanceof Error ? err.message : 'Не удалось переключить страницу AoC',
          });
        });
      return true;
    }

    // 5. Navigate inspected AoC tab to a chosen year calendar page
    if (
      msg.type === 'PANEL_NAVIGATE_YEAR' &&
      typeof msg.tabId === 'number' &&
      typeof msg.year === 'number'
    ) {
      const year = msg.year;
      if (!Number.isInteger(year) || year < 2015 || year > 2100) {
        sendResponse({ ok: false, error: 'Некорректный год Advent of Code' });
        return false;
      }

      const url = `https://adventofcode.com/${year}`;
      chrome.tabs
        .update(msg.tabId, { url })
        .then(() => {
          sendResponse({ ok: true, data: { url } });
        })
        .catch((err) => {
          sendResponse({
            ok: false,
            error: err instanceof Error ? err.message : 'Не удалось переключить год AoC',
          });
        });
      return true;
    }

    return false;
  });
});
