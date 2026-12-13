// Shared accessible UI helpers for IdeWorkbench, Playground, and TryInPlayground:
// roving-tabindex tablists, keyboard+pointer splitters, editor indentation keydown,
// part output rendering, and millisecond formatting.

import type { RunResult } from './wasmRunner';

export function formatMs(ms: number): string {
  if (ms < 0.01) return '< 0.01 ms';
  if (ms < 10) return `${ms.toFixed(2)} ms`;
  return `${ms.toFixed(1)} ms`;
}

export function bindRovingTablist(
  tabs: HTMLButtonElement[],
  onActivate: (tab: HTMLButtonElement, focusTab: boolean) => void
): void {
  tabs.forEach((btn, idx) => {
    btn.addEventListener('click', () => {
      onActivate(btn, false);
    });
    btn.addEventListener('keydown', (e) => {
      let nextIdx = -1;
      if (e.key === 'ArrowRight') {
        nextIdx = (idx + 1) % tabs.length;
      } else if (e.key === 'ArrowLeft') {
        nextIdx = (idx - 1 + tabs.length) % tabs.length;
      } else if (e.key === 'Home') {
        nextIdx = 0;
      } else if (e.key === 'End') {
        nextIdx = tabs.length - 1;
      }
      if (nextIdx >= 0 && tabs[nextIdx]) {
        e.preventDefault();
        onActivate(tabs[nextIdx], true);
      }
    });
  });
}

export interface AccessibleSplitterOptions {
  splitter: HTMLElement;
  container: HTMLElement;
  cssVar: string;
  orientation: 'vertical' | 'horizontal';
  minPct: number;
  maxPct: number;
  defaultPct: number;
  /** True when growing CSS var moves splitter toward the start edge (e.g. right dock width). */
  invertAxis?: boolean;
  isDisabled?: () => boolean;
}

export function bindAccessibleSplitter(opts: AccessibleSplitterOptions): void {
  const {
    splitter,
    container,
    cssVar,
    orientation,
    minPct,
    maxPct,
    defaultPct,
    invertAxis = false,
    isDisabled,
  } = opts;

  let currentPct = defaultPct;

  const clamp = (value: number) => Math.min(maxPct, Math.max(minPct, value));

  const applyPct = (pct: number) => {
    currentPct = clamp(pct);
    container.style.setProperty(cssVar, `${currentPct.toFixed(2)}%`);
    splitter.setAttribute('aria-valuenow', String(Math.round(currentPct)));
  };

  const resetPct = () => {
    currentPct = defaultPct;
    container.style.removeProperty(cssVar);
    splitter.setAttribute('aria-valuenow', String(Math.round(defaultPct)));
  };

  splitter.setAttribute('aria-valuemin', String(minPct));
  splitter.setAttribute('aria-valuemax', String(maxPct));
  splitter.setAttribute('aria-valuenow', String(Math.round(defaultPct)));
  if (!splitter.hasAttribute('tabindex')) {
    splitter.tabIndex = 0;
  }

  splitter.addEventListener('pointerdown', (e) => {
    if (isDisabled?.()) return;
    e.preventDefault();
    splitter.setPointerCapture(e.pointerId);
    splitter.classList.add('is-dragging');

    const onMove = (ev: PointerEvent) => {
      const rect = container.getBoundingClientRect();
      if (orientation === 'vertical') {
        if (rect.width <= 0) return;
        const size = invertAxis ? rect.right - ev.clientX : ev.clientX - rect.left;
        applyPct((size / rect.width) * 100);
      } else {
        if (rect.height <= 0) return;
        const size = invertAxis ? rect.bottom - ev.clientY : ev.clientY - rect.top;
        applyPct((size / rect.height) * 100);
      }
    };

    const onUp = () => {
      splitter.classList.remove('is-dragging');
      splitter.removeEventListener('pointermove', onMove);
      splitter.removeEventListener('pointerup', onUp);
      splitter.removeEventListener('pointercancel', onUp);
    };

    splitter.addEventListener('pointermove', onMove);
    splitter.addEventListener('pointerup', onUp);
    splitter.addEventListener('pointercancel', onUp);
  });

  splitter.addEventListener('dblclick', () => {
    if (isDisabled?.()) return;
    resetPct();
  });

  splitter.addEventListener('keydown', (e) => {
    if (isDisabled?.()) return;
    const step = e.shiftKey ? 5 : 2;
    const dir = invertAxis ? -1 : 1;

    if (orientation === 'vertical') {
      if (e.key === 'ArrowRight') {
        e.preventDefault();
        applyPct(currentPct + step * dir);
        return;
      }
      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        applyPct(currentPct - step * dir);
        return;
      }
    } else {
      if (e.key === 'ArrowDown') {
        e.preventDefault();
        applyPct(currentPct + step * dir);
        return;
      }
      if (e.key === 'ArrowUp') {
        e.preventDefault();
        applyPct(currentPct - step * dir);
        return;
      }
    }

    if (e.key === 'Home') {
      e.preventDefault();
      applyPct(invertAxis ? maxPct : minPct);
      return;
    }
    if (e.key === 'End') {
      e.preventDefault();
      applyPct(invertAxis ? minPct : maxPct);
      return;
    }
    if (e.key === 'Enter') {
      e.preventDefault();
      resetPct();
    }
  });
}

export interface EditorKeydownCallbacks {
  onRun: () => void;
  onCodeMutated: () => void;
}

export function handleEditorKeydown(
  e: KeyboardEvent,
  codeInput: HTMLTextAreaElement,
  callbacks: EditorKeydownCallbacks
): void {
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
    e.preventDefault();
    callbacks.onRun();
    return;
  }

  if (e.key === 'Tab') {
    e.preventDefault();
    const start = codeInput.selectionStart;
    const end = codeInput.selectionEnd;
    const val = codeInput.value;
    let mutated = false;
    if (!e.shiftKey) {
      codeInput.value = val.slice(0, start) + '    ' + val.slice(end);
      codeInput.selectionStart = codeInput.selectionEnd = start + 4;
      mutated = true;
    } else {
      const lineStart = start === 0 ? 0 : val.lastIndexOf('\n', start - 1) + 1;
      const linePrefix = val.slice(lineStart, lineStart + 4);
      const spaces = linePrefix.match(/^ {1,4}/)?.[0].length || 0;
      if (spaces > 0) {
        codeInput.value = val.slice(0, lineStart) + val.slice(lineStart + spaces);
        codeInput.selectionStart = Math.max(lineStart, start - spaces);
        codeInput.selectionEnd = Math.max(lineStart, end - spaces);
        mutated = true;
      }
    }
    if (mutated) {
      callbacks.onCodeMutated();
    }
    return;
  }

  if (e.key === 'Enter' && !e.shiftKey && !e.altKey) {
    const start = codeInput.selectionStart;
    const end = codeInput.selectionEnd;
    const val = codeInput.value;
    const lineStart = start === 0 ? 0 : val.lastIndexOf('\n', start - 1) + 1;
    const currentLine = val.slice(lineStart, start);
    const baseIndent = currentLine.match(/^ */)?.[0] || '';
    const extra = currentLine.trimEnd().endsWith(':') ? '    ' : '';
    if (baseIndent.length > 0 || extra.length > 0) {
      e.preventDefault();
      const insert = '\n' + baseIndent + extra;
      codeInput.value = val.slice(0, start) + insert + val.slice(end);
      codeInput.selectionStart = codeInput.selectionEnd = start + insert.length;
      callbacks.onCodeMutated();
    }
  }
}

export interface PartOutputElements {
  partsGrid: HTMLElement;
  commonBox: HTMLElement;
  commonOut: HTMLElement;
  part1Box: HTMLElement;
  part1Label: HTMLElement;
  part1Out: HTMLElement;
  part1Ms: HTMLElement;
  part2Box: HTMLElement;
  part2Label: HTMLElement;
  part2Out: HTMLElement;
  part2Ms: HTMLElement;
  timingBadge: HTMLElement;
}

export function renderPartOutputs(
  els: PartOutputElements,
  res: Pick<RunResult, 'setup_output' | 'main_output' | 'stdout' | 'output' | 'part1' | 'part2'>,
  profile: 'aoc' | 'core' = 'aoc'
): void {
  const timings: string[] = [];
  const commonLabelEl = els.commonBox.querySelector<HTMLElement>('[data-role="common-label"]');
  const coreDirectOutput = res.main_output ?? res.stdout ?? res.output ?? null;

  if (profile === 'core' && !res.part1 && !res.part2 && coreDirectOutput !== null) {
    const text = coreDirectOutput;
    els.commonBox.hidden = false;
    els.commonBox.classList.remove('is-interrupted');
    if (commonLabelEl) commonLabelEl.textContent = 'main() · stdout';
    els.commonOut.textContent = text.trimEnd() || '(нет вывода)';
  } else if (res.setup_output && res.setup_output.length > 0) {
    els.commonBox.hidden = false;
    els.commonBox.classList.add('is-interrupted');
    if (commonLabelEl) commonLabelEl.textContent = 'const / common · до ошибки';
    els.commonOut.textContent = res.setup_output.trimEnd() || res.setup_output;
  } else {
    els.commonBox.hidden = true;
    els.commonOut.textContent = '';
  }

  if (res.part1 && (!res.part1.interrupted || res.part1.output.length > 0)) {
    els.part1Box.hidden = false;
    const interrupted = Boolean(res.part1.interrupted);
    els.part1Box.classList.toggle('is-interrupted', interrupted);
    const p1Base = profile === 'core' ? 'main() · stdout' : 'part1';
    els.part1Label.textContent = interrupted ? `${p1Base} · прервано` : p1Base;
    els.part1Out.textContent = interrupted
      ? res.part1.output.trimEnd() || res.part1.output
      : res.part1.output.trimEnd() || '(нет вывода)';
    els.part1Ms.textContent = formatMs(res.part1.ms);
    timings.push(`${profile === 'core' ? 'main' : 'part1'}: ${formatMs(res.part1.ms)}`);
  } else {
    els.part1Box.hidden = true;
    els.part1Box.classList.remove('is-interrupted');
    els.part1Label.textContent = profile === 'core' ? 'main() · stdout' : 'part1';
    els.part1Ms.textContent = '';
  }

  if (res.part2 && (!res.part2.interrupted || res.part2.output.length > 0)) {
    els.part2Box.hidden = false;
    const interrupted = Boolean(res.part2.interrupted);
    els.part2Box.classList.toggle('is-interrupted', interrupted);
    els.part2Label.textContent = interrupted ? 'part2 · прервано' : 'part2';
    els.part2Out.textContent = interrupted
      ? res.part2.output.trimEnd() || res.part2.output
      : res.part2.output.trimEnd() || '(нет вывода)';
    els.part2Ms.textContent = formatMs(res.part2.ms);
    timings.push(`part2: ${formatMs(res.part2.ms)}`);
  } else {
    els.part2Box.hidden = true;
    els.part2Box.classList.remove('is-interrupted');
    els.part2Label.textContent = 'part2';
    els.part2Ms.textContent = '';
  }

  els.partsGrid.hidden = els.commonBox.hidden && els.part1Box.hidden && els.part2Box.hidden;
  els.timingBadge.textContent = timings.join('  ·  ');
}
