import { isAllowedAocTabUrl } from '@/core/messaging/mv3Policy';

const AOC_ORIGIN = 'https://adventofcode.com';

let panelCreated = false;

function createStudioPanelOnce(): void {
  if (panelCreated) return;
  panelCreated = true;
  chrome.devtools.panels.create('AoC Studio', 'icons/icon-16.png', 'panel.html');
}

function evalIsAocOrigin(): Promise<boolean> {
  return new Promise((resolve) => {
    try {
      chrome.devtools.inspectedWindow.eval(
        `location.origin === "${AOC_ORIGIN}"`,
        (result, exceptionInfo) => {
          if (exceptionInfo) {
            resolve(false);
            return;
          }
          resolve((result as unknown) === true);
        },
      );
    } catch {
      resolve(false);
    }
  });
}

async function checkAndAttach(): Promise<void> {
  if (panelCreated) return;
  const tabId = chrome.devtools?.inspectedWindow?.tabId;
  if (typeof tabId !== 'number' || tabId < 0) return;

  // Step 1: Fast <1ms ping to AoC content script (zero eval on non-AoC sites!)
  try {
    const resp = (await chrome.runtime.sendMessage({
      type: 'AOC_TAB_CHECK',
      tabId,
    })) as { isAoc?: boolean } | undefined;
    if (resp?.isAoc) {
      createStudioPanelOnce();
      return;
    }
  } catch {
    // Fall through to post-install already-open AoC tab fallback
  }

  // Step 2: Only if content script wasn't attached yet (e.g., tab open before extension install)
  const isAoc = await evalIsAocOrigin();
  if (isAoc) {
    createStudioPanelOnce();
  }
}

void checkAndAttach();

chrome.devtools.network.onNavigated.addListener((url) => {
  if (isAllowedAocTabUrl(url)) {
    createStudioPanelOnce();
  }
});
