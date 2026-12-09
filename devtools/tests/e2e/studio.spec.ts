import { existsSync, mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium, expect, test } from '@playwright/test';

async function auditTypography(page: import('@playwright/test').Page, label: string) {
  const report = await page.evaluate(() => {
    const bodySize = Number.parseFloat(getComputedStyle(document.body).fontSize);
    const violations: Array<{ tag: string; cls: string; text: string; size: number }> = [];

    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_ELEMENT);
    let node = walker.nextNode() as HTMLElement | null;
    while (node) {
      const style = getComputedStyle(node);
      const rect = node.getBoundingClientRect();
      const visible =
        style.display !== 'none' &&
        style.visibility !== 'hidden' &&
        Number.parseFloat(style.opacity || '1') > 0 &&
        rect.width > 0 &&
        rect.height > 0;

      if (visible) {
        const hasDirectText = Array.from(node.childNodes).some(
          (n) => n.nodeType === 3 && (n.textContent?.trim().length ?? 0) > 0,
        );
        const isInput =
          node.tagName === 'INPUT' || node.tagName === 'TEXTAREA' || node.tagName === 'SELECT';
        if (hasDirectText || isInput) {
          const size = Number.parseFloat(style.fontSize);
          if (Number.isFinite(size) && size < 11.99) {
            violations.push({
              tag: node.tagName,
              cls: node.className.toString().slice(0, 60),
              text: (node.textContent ?? '').trim().slice(0, 40),
              size,
            });
          }
        }
      }
      node = walker.nextNode() as HTMLElement | null;
    }

    return { bodySize, violations };
  });

  expect(report.bodySize, `${label}: body font-size must be 16px`).toBe(16);
  expect(report.violations, `${label}: found elements below 12px`).toEqual([]);
}

function parseRgb(cssColor: string): [number, number, number] {
  const match = cssColor.match(
    /rgba?\(\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)\s*,\s*(\d+(?:\.\d+)?)/,
  );
  if (!match) {
    throw new Error(`Unexpected CSS color format: ${cssColor}`);
  }
  return [Number(match[1]), Number(match[2]), Number(match[3])];
}

function relativeLuminance([r, g, b]: [number, number, number]): number {
  const chan = [r, g, b].map((v) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * chan[0]! + 0.7152 * chan[1]! + 0.0722 * chan[2]!;
}

function contrastRatio(fg: string, bg: string): number {
  const l1 = relativeLuminance(parseRgb(fg));
  const l2 = relativeLuminance(parseRgb(bg));
  return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
}

async function auditWhiteTextContrast(
  page: import('@playwright/test').Page,
  selector: string,
  label: string,
  opts: { checkRest: boolean } = { checkRest: true },
) {
  const loc = page.locator(selector).first();
  await expect(loc, `${label}: button must be visible`).toBeVisible();

  const readStyle = async () => {
    const styles = await loc.evaluate((el) => {
      const cs = getComputedStyle(el);
      return { color: cs.color, bg: cs.backgroundColor };
    });
    return {
      ...styles,
      contrast: contrastRatio(styles.color, styles.bg),
    };
  };

  if (opts.checkRest) {
    await expect
      .poll(
        async () => {
          const s = await readStyle();
          return s.color === 'rgb(255, 255, 255)' && s.contrast >= 4.5;
        },
        { message: `${label} (rest): expected white text with >= 4.5:1 contrast` },
      )
      .toBe(true);
  }

  await loc.hover();
  await expect
    .poll(
      async () => {
        const s = await readStyle();
        return s.color === 'rgb(255, 255, 255)' && s.contrast >= 4.5;
      },
      { message: `${label} (hover): expected white text with >= 4.5:1 contrast` },
    )
    .toBe(true);
  await page.mouse.move(0, 0);
}

test.describe('AoC Studio E2E, Live WASM Worker & Typography Audit', () => {
  test('full 2026/day/3 workflow: lore collapse, advisor template insert, live WASM 4/4 PASS, personal input & answer fill', async ({
    page,
  }) => {
    const consoleErrors: string[] = [];
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => consoleErrors.push(err.message));

    await page.setViewportSize({ width: 1280, height: 680 });
    await page.goto('/harness.html?scenario=2026-day3');

    await expect(page.getByTestId('wasm-status')).toContainText('WASM готов');
    await expect(page.getByTestId('day-badge')).toContainText('2026 · День 3');
    await expect(page.getByTestId('lore-group').first()).toBeVisible();
    await expect(page.getByTestId('algo-card-sparse-vec-comb').first()).toBeVisible();

    // Hover a purified rule block to trigger AoC page DOM highlight without duplicating EN quote
    const ruleBlock = page.locator('[data-testid="layout-wide"] [data-block-id="2026-3-p1-b2"]');
    await ruleBlock.hover();
    const highlighted = await page.evaluate(() =>
      (window as unknown as { __AOC_STUDIO_HARNESS__: { getLastHighlightedBlockId: () => string | null } })
        .__AOC_STUDIO_HARNESS__.getLastHighlightedBlockId(),
    );
    expect(highlighted).toBe('2026-3-p1-b2');
    await expect(page.locator('.en-quote')).toHaveCount(0);
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="brief-pane"]'),
    ).not.toContainText('EN оригинал');

    // Insert verified `tpl-sparse-vec2d` template from Advisor card
    await page
      .locator('[data-testid="layout-wide"] [data-testid="insert-template-tpl-sparse-vec2d"]')
      .click();
    await expect(page.getByTestId('studio-toast')).toContainText('Шаблон');

    // Run all 4 extracted examples in real aoclang-wasm Web Worker
    await page.locator('[data-testid="layout-wide"] [data-testid="run-examples-btn"]').click();
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="test-summary-pill"]'),
    ).toContainText('4/4 PASS');

    for (const id of ['p1-ex1', 'p1-ex2', 'p1-ex3', 'p1-ex4']) {
      await expect(
        page.locator(`[data-testid="layout-wide"] [data-testid="test-status-${id}"]`),
      ).toHaveText('PASS');
    }

    // Run on personal input, push answer to AoC page field, and test Submit button next to Copy
    await page.locator('[data-testid="layout-wide"] [data-testid="run-personal-btn"]').click();
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="personal-part1"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="copy-answer-p1"]'),
    ).toBeVisible();
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]'),
    ).toBeVisible();
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-wide"] [data-testid="submit-answer-p1"]',
      'submit-answer-p1',
    );
    await page.locator('[data-testid="layout-wide"] [data-testid="fill-answer-p1"]').click();

    const filled = await page.evaluate(() =>
      (
        window as unknown as {
          __AOC_STUDIO_HARNESS__: {
            getLastFilledAnswer: () => { part: number; value: string } | null;
          };
        }
      ).__AOC_STUDIO_HARNESS__.getLastFilledAnswer(),
    );
    expect(filled?.part).toBe(1);
    expect(Number(filled?.value)).toBeGreaterThan(0);

    // Submit never-submitted answer -> records submission & hides Submit button for that value
    await page.locator('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]').click();
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="submit-answer-p1"]'),
    ).toHaveCount(0);
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="submitted-badge-p1"]'),
    ).toContainText('Принято');

    const submitted = await page.evaluate(() =>
      (
        window as unknown as {
          __AOC_STUDIO_HARNESS__: {
            getLastSubmittedAnswer: () => { part: number; value: string } | null;
          };
        }
      ).__AOC_STUDIO_HARNESS__.getLastSubmittedAnswer(),
    );
    expect(submitted).toEqual(filled);

    // Check generated.rs tab (CodeMirror 6 virtualizes viewport, so assert top generated symbols)
    await page.locator('[data-testid="layout-wide"] [data-testid="tab-rust"]').click();
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="playground-pane"]'),
    ).toContainText('fn aoc_part1');

    // Test VS Code collapsible left sidebar sections
    const briefPane = page.locator('[data-testid="layout-wide"] [data-testid="brief-pane"]');
    const advisorPane = page.locator('[data-testid="layout-wide"] [data-testid="algo-advisor"]');
    const initialBriefBox = await briefPane.boundingBox();
    await page.locator('[data-testid="layout-wide"] [data-testid="toggle-section-advisor"]').click();
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="algo-card-sparse-vec-comb"]'),
    ).toHaveCount(0);
    const expandedBriefBox = await briefPane.boundingBox();
    expect(expandedBriefBox!.height).toBeGreaterThan(initialBriefBox!.height + 100);

    await page.locator('[data-testid="layout-wide"] [data-testid="toggle-section-advisor"]').click();
    await page.locator('[data-testid="layout-wide"] [data-testid="toggle-section-brief"]').click();
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="brief-body"]'),
    ).toHaveCount(0);
    const expandedAdvisorBox = await advisorPane.boundingBox();
    expect(expandedAdvisorBox!.height).toBeGreaterThan(380);
    await page.locator('[data-testid="layout-wide"] [data-testid="toggle-section-brief"]').click();

    // Test Full-Window Editor maximize button (hides left and right sidebars)
    const centerPane = page.getByTestId('split-pane-center');
    const normalCenterBox = await centerPane.boundingBox();
    await page.locator('[data-testid="layout-wide"] [data-testid="toggle-editor-expand-btn"]').click();
    await expect(page.getByTestId('split-pane-left')).toBeHidden();
    await expect(page.getByTestId('split-pane-right')).toBeHidden();
    const expandedCenterBox = await centerPane.boundingBox();
    expect(expandedCenterBox!.width).toBeGreaterThan(1200);
    expect(expandedCenterBox!.width).toBeGreaterThan(normalCenterBox!.width + 400);
    await page.locator('[data-testid="layout-wide"] [data-testid="toggle-editor-expand-btn"]').click();
    await expect(page.getByTestId('split-pane-left')).toBeVisible();
    await expect(page.getByTestId('split-pane-right')).toBeVisible();

    // Switch days via the stylized DaySelector dropdown (only Days 1..3 unlocked for 2026)
    await page.getByTestId('day-trigger').click();
    await expect(page.getByTestId('day-dropdown-menu')).toBeVisible();
    await expect(page.getByTestId('day-available-count')).toHaveText('3/12');
    await expect(page.getByTestId('day-option-1')).toBeVisible();
    await expect(page.getByTestId('day-option-2')).toBeVisible();
    await expect(page.getByTestId('day-option-3')).toBeVisible();
    await expect(page.getByTestId('day-option-4')).toHaveCount(0);

    await page.getByTestId('day-option-1').click();
    await expect(page.getByTestId('day-dropdown-menu')).toHaveCount(0);
    await expect(page.getByTestId('day-badge')).toContainText('2026 · День 1');
    await expect(page.getByTestId('stars-badge')).toContainText('Решено');

    const navigatedToDay1 = await page.evaluate(() =>
      (
        window as unknown as {
          __AOC_STUDIO_HARNESS__: {
            getLastNavigatedTarget: () => { year: number; day: number | null; url: string } | null;
          };
        }
      ).__AOC_STUDIO_HARNESS__.getLastNavigatedTarget(),
    );
    expect(navigatedToDay1).toEqual({
      year: 2026,
      day: 1,
      url: 'https://adventofcode.com/2026/day/1',
    });

    // Switch year via the stylized YearSelector dropdown (2015..2026)
    await page.getByTestId('year-trigger').click();
    await expect(page.getByTestId('year-dropdown-menu')).toBeVisible();
    await expect(page.getByTestId('year-available-count')).toHaveText('12');
    await page.getByTestId('year-option-2025').click();
    await expect(page.getByTestId('year-dropdown-menu')).toHaveCount(0);
    await expect(page.getByTestId('year-trigger')).toContainText('2025');
    await expect(page.getByTestId('day-trigger')).toContainText('Выбрать день');
    const navigatedToYear2025 = await page.evaluate(() =>
      (
        window as unknown as {
          __AOC_STUDIO_HARNESS__: {
            getLastNavigatedTarget: () => { year: number; day: number | null; url: string } | null;
          };
        }
      ).__AOC_STUDIO_HARNESS__.getLastNavigatedTarget(),
    );
    expect(navigatedToYear2025).toEqual({
      year: 2025,
      day: null,
      url: 'https://adventofcode.com/2025',
    });

    // Switch scenarios (`2023-day6` 1* and `2025-day12` Final Day)
    await page.getByTestId('scenario-select').selectOption('2023-day6');
    await expect(page.getByTestId('stars-badge')).toContainText('Часть 2 открыта');
    await page.getByTestId('day-trigger').click();
    await expect(page.getByTestId('day-available-count')).toHaveText('25/25');
    await page.keyboard.press('Escape');
    await expect(page.getByTestId('day-dropdown-menu')).toHaveCount(0);

    await page.getByTestId('scenario-select').selectOption('2025-day12');
    await expect(page.getByTestId('stars-badge')).toContainText('Решено');

    expect(consoleErrors).toEqual([]);
  });

  test('kills runaway infinite loop via Stop button and recovers WASM Worker immediately', async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1280, height: 680 });
    await page.goto('/harness.html?scenario=2026-day3');
    await expect(page.getByTestId('wasm-status')).toContainText('WASM готов');

    const editorContent = page.locator(
      '[data-testid="layout-wide"] [data-testid="code-editor"] .cm-content',
    );
    await editorContent.click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+A' : 'Control+A');
    await page.keyboard.insertText('part1:\n    x = 0\n    while true:\n        x += 1\n    print(x)\n');

    await page.locator('[data-testid="layout-wide"] [data-testid="run-personal-btn"]').click();
    const killBtn = page.locator('[data-testid="layout-wide"] [data-testid="kill-run-btn"]');
    // Either user kills it before 100M step limit or step limit catches it; click kill as soon as visible
    if (await killBtn.isVisible({ timeout: 2000 }).catch(() => false)) {
      await killBtn.click();
    }

    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="run-examples-btn"]'),
    ).toBeVisible();

    // Immediately run a clean valid program to verify warm worker respawn succeeded
    await editorContent.click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+A' : 'Control+A');
    await page.keyboard.insertText('part1:\n    print(777)\n');
    await page.locator('[data-testid="layout-wide"] [data-testid="run-personal-btn"]').click();
    await expect(
      page.locator('[data-testid="layout-wide"] [data-testid="personal-part1"]'),
    ).toContainText('777');
  });

  test('shows collapsible, mouse-resizable full-output split pane under code when running a specific example', async ({
    page,
  }) => {
    const consoleErrors: string[] = [];
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => consoleErrors.push(err.message));

    await page.setViewportSize({ width: 1280, height: 680 });
    await page.goto('/harness.html?scenario=2026-day3');
    await expect(page.getByTestId('wasm-status')).toContainText('WASM готов');

    const wide = page.locator('[data-testid="layout-wide"]');
    await expect(wide.getByTestId('example-output-pane')).toHaveCount(0);

    // Enter a program that prints multiple debug lines before the final answer
    const editorContent = wide.locator('[data-testid="code-editor"] .cm-content');
    await editorContent.click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+A' : 'Control+A');
    await page.keyboard.insertText(
      [
        'common:',
        '    lines = input().lines()',
        '',
        'part1:',
        '    print("debug-rows:", len(lines))',
        '    print("first-row:", lines[0])',
        '    print("last-row:", lines[len(lines) - 1])',
        '    print(1)',
        '',
      ].join('\n'),
    );

    // Run a specific example card -> split output opens underneath the code editor with full stdout
    await wide.getByTestId('run-case-p1-ex1').click();

    const outputPane = wide.getByTestId('example-output-pane');
    const editorSlot = wide.getByTestId('playground-editor-slot');
    const resizer = wide.getByTestId('example-output-resizer');

    await expect(outputPane).toBeVisible();
    await expect(resizer).toBeVisible();
    await expect(wide.getByTestId('example-output-status')).toHaveText('PASS');
    await expect(wide.getByTestId('example-output-lines')).toContainText('4 стр.');

    const fullPre = wide.getByTestId('example-output-pre');
    await expect(fullPre).toContainText('debug-rows: 3');
    await expect(fullPre).toContainText('first-row: .#.#.');
    await expect(fullPre).toContainText('last-row: .#.#.');
    await expect(fullPre).toContainText('\n1\n');

    // Verify split pane is physically below the editor
    const editorBox0 = (await editorSlot.boundingBox())!;
    const outputBox0 = (await outputPane.boundingBox())!;
    expect(outputBox0.y).toBeGreaterThanOrEqual(editorBox0.y + editorBox0.height);
    expect(outputBox0.height).toBeGreaterThan(120);

    // Drag the horizontal sash UP with the mouse -> output pane grows, editor shrinks
    const resizerBox0 = (await resizer.boundingBox())!;
    const cx = resizerBox0.x + resizerBox0.width / 2;
    const cy = resizerBox0.y + resizerBox0.height / 2;
    await page.mouse.move(cx, cy);
    await page.mouse.down();
    await page.mouse.move(cx, cy - 100, { steps: 8 });
    await page.mouse.up();

    const outputBoxGrown = (await outputPane.boundingBox())!;
    const editorBoxShrunk = (await editorSlot.boundingBox())!;
    expect(outputBoxGrown.height).toBeGreaterThan(outputBox0.height + 60);
    expect(editorBoxShrunk.height).toBeLessThan(editorBox0.height - 60);

    // Drag the horizontal sash DOWN with the mouse -> output pane shrinks
    const resizerBox1 = (await resizer.boundingBox())!;
    const cy1 = resizerBox1.y + resizerBox1.height / 2;
    await page.mouse.move(cx, cy1);
    await page.mouse.down();
    await page.mouse.move(cx, cy1 + 140, { steps: 8 });
    await page.mouse.up();

    const outputBoxShrunk = (await outputPane.boundingBox())!;
    expect(outputBoxShrunk.height).toBeLessThan(outputBoxGrown.height - 80);

    // Double-click sash resets back to default proportion
    await resizer.dblclick();
    const outputBoxReset = (await outputPane.boundingBox())!;
    expect(Math.abs(outputBoxReset.height - outputBox0.height)).toBeLessThan(12);

    // Typography check (>= 12px) in both themes while split output pane is open
    await auditTypography(page, 'example-output-wide-initial-theme');
    await page.getByTestId('theme-toggle-btn').click();
    await auditTypography(page, 'example-output-wide-toggled-theme');
    await page.getByTestId('theme-toggle-btn').click();

    // Collapse split section -> body & resizer hide, editor reclaims vertical space
    await wide.getByTestId('toggle-example-output').click();
    await expect(wide.getByTestId('example-output-body')).toHaveCount(0);
    await expect(resizer).toHaveCount(0);
    const collapsedOutputBox = (await outputPane.boundingBox())!;
    const expandedEditorBox = (await editorSlot.boundingBox())!;
    expect(collapsedOutputBox.height).toBeLessThanOrEqual(46);
    expect(expandedEditorBox.height).toBeGreaterThan(editorBox0.height + 120);

    // Expand split section again -> body & resizer return
    await wide.getByTestId('toggle-example-output').click();
    await expect(wide.getByTestId('example-output-body')).toBeVisible();
    await expect(resizer).toBeVisible();

    // Running another specific example while collapsed auto-expands and shows the new output
    await wide.getByTestId('toggle-example-output').click();
    await expect(wide.getByTestId('example-output-body')).toHaveCount(0);
    await wide.getByTestId('run-case-p1-ex4').click();
    await expect(wide.getByTestId('example-output-body')).toBeVisible();
    await expect(wide.getByTestId('example-output-pre')).toContainText('first-row: ###');

    // Narrow layout: running a specific example switches to code tab with split output visible & >= 12px
    await page.setViewportSize({ width: 500, height: 900 });
    const narrow = page.locator('[data-testid="layout-narrow"]');
    await expect(narrow).toBeVisible();
    await page.getByTestId('narrow-tab-tests').click();
    await narrow.getByTestId('run-case-p1-ex2').click();
    await expect(narrow.getByTestId('example-output-pane')).toBeVisible();
    await expect(narrow.getByTestId('example-output-pre')).toContainText('debug-rows: 4');
    await auditTypography(page, 'example-output-narrow');

    expect(consoleErrors).toEqual([]);
  });

  test('enforces >= 12px minimum font size and 16px body across dark/light themes and wide/narrow DevTools layouts', async ({
    page,
  }) => {
    const consoleErrors: string[] = [];
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => consoleErrors.push(err.message));

    // 1. Wide (bottom-docked DevTools) — initial host theme
    await page.setViewportSize({ width: 1280, height: 460 });
    await page.goto('/harness.html?scenario=2026-day3');
    await expect(page.getByTestId('wasm-status')).toContainText('WASM готов');
    await expect(page.getByTestId('layout-wide')).toBeVisible();
    const initialTheme = (await page.locator('html').getAttribute('data-theme')) ?? 'dark';
    const oppositeTheme = initialTheme === 'dark' ? 'light' : 'dark';
    await auditTypography(page, `wide-${initialTheme}`);
    await page.getByTestId('year-trigger').click();
    await expect(page.getByTestId('year-dropdown-menu')).toBeVisible();
    await auditTypography(page, `wide-${initialTheme}-year-dropdown-open`);
    await page.keyboard.press('Escape');
    await page.getByTestId('day-trigger').click();
    await expect(page.getByTestId('day-dropdown-menu')).toBeVisible();
    await auditTypography(page, `wide-${initialTheme}-day-dropdown-open`);
    await page.keyboard.press('Escape');
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-wide"] .btn-primary',
      `wide-${initialTheme}-btn-primary`,
    );
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-wide"] .btn-insert',
      `wide-${initialTheme}-btn-insert`,
    );
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-wide"] .btn-gold',
      `wide-${initialTheme}-btn-gold`,
      { checkRest: false },
    );
    await expect(
      page.locator('[data-testid="layout-wide"] .btn-insert').first(),
    ).not.toContainText('tpl-');

    // 2. Wide — toggled opposite theme
    await page.getByTestId('theme-toggle-btn').click();
    await expect(page.locator('html')).toHaveAttribute('data-theme', oppositeTheme);
    await auditTypography(page, `wide-${oppositeTheme}`);
    await page.getByTestId('year-trigger').click();
    await expect(page.getByTestId('year-dropdown-menu')).toBeVisible();
    await auditTypography(page, `wide-${oppositeTheme}-year-dropdown-open`);
    await page.keyboard.press('Escape');
    await page.getByTestId('day-trigger').click();
    await expect(page.getByTestId('day-dropdown-menu')).toBeVisible();
    await auditTypography(page, `wide-${oppositeTheme}-day-dropdown-open`);
    await page.keyboard.press('Escape');
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-wide"] .btn-primary',
      `wide-${oppositeTheme}-btn-primary`,
    );
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-wide"] .btn-insert',
      `wide-${oppositeTheme}-btn-insert`,
    );
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-wide"] .btn-gold',
      `wide-${oppositeTheme}-btn-gold`,
      { checkRest: false },
    );

    // 3. Narrow (right-docked DevTools) — opposite theme across all 3 tabs
    await page.setViewportSize({ width: 500, height: 900 });
    await expect(page.getByTestId('layout-narrow')).toBeVisible();
    await auditTypography(page, `narrow-${oppositeTheme}-brief`);
    await page.getByTestId('day-trigger').click();
    await expect(page.getByTestId('day-dropdown-menu')).toBeVisible();
    const dropdownBox = await page.getByTestId('day-dropdown-menu').boundingBox();
    expect(dropdownBox).not.toBeNull();
    expect(dropdownBox!.x).toBeGreaterThanOrEqual(0);
    expect(dropdownBox!.x + dropdownBox!.width).toBeLessThanOrEqual(500);
    await auditTypography(page, `narrow-${oppositeTheme}-day-dropdown-open`);
    await page.keyboard.press('Escape');
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-narrow"] .bar-primary',
      `narrow-${oppositeTheme}-bar-primary`,
    );
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-narrow"] .bar-gold',
      `narrow-${oppositeTheme}-bar-gold`,
      { checkRest: false },
    );
    await page.getByTestId('narrow-tab-code').click();
    await auditTypography(page, `narrow-${oppositeTheme}-code`);
    await page.getByTestId('narrow-tab-tests').click();
    await auditTypography(page, `narrow-${oppositeTheme}-tests`);

    // 4. Narrow — back to initial theme, then 3rd click returns to `⚙ Авто`
    await page.getByTestId('theme-toggle-btn').click();
    await expect(page.locator('html')).toHaveAttribute('data-theme', initialTheme);
    await auditTypography(page, `narrow-${initialTheme}-tests`);
    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-narrow"] .bar-primary',
      `narrow-${initialTheme}-bar-primary`,
    );
    await page.getByTestId('theme-toggle-btn').click();
    await expect(page.getByTestId('theme-toggle-btn')).toContainText('⚙ Авто');

    expect(consoleErrors).toEqual([]);
  });

  test('enforces >= 12px typography on CodeMirror lint tooltips & Mod-F search panel in dark/light themes and mounts only 1 CodeEditor (NEW-D1)', async ({
    page,
  }) => {
    const consoleErrors: string[] = [];
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => consoleErrors.push(err.message));

    await page.setViewportSize({ width: 1280, height: 680 });
    await page.goto('/harness.html?scenario=2026-day3');
    await expect(page.getByTestId('wasm-status')).toContainText('WASM готов');

    // Only 1 CodeEditor mounted in wide viewport (v-if, no duplicate narrow CodeMirror)
    await expect(page.getByTestId('code-editor')).toHaveCount(1);

    const editorContent = page.locator(
      '[data-testid="layout-wide"] [data-testid="code-editor"] .cm-content',
    );
    await editorContent.click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+A' : 'Control+A');
    await page.keyboard.insertText('part1:\n    x = 1 +\n    print(x)\n');

    // Wait for WASM lint error gutter marker + range and open Mod-F search panel
    const lintMarker = page.locator('.cm-lint-marker-error').first();
    await expect(lintMarker).toBeVisible();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+f' : 'Control+f');
    const searchPanel = page.locator('.cm-panel.cm-search');
    await expect(searchPanel).toBeVisible();

    // Hover lint marker to display `.cm-tooltip-lint` + `.cm-diagnosticSource`
    await lintMarker.hover();
    const lintTooltip = page.locator('.cm-tooltip-lint');
    await expect(lintTooltip).toBeVisible();
    const diagSourceSize = await page
      .locator('.cm-tooltip-lint .cm-diagnosticSource')
      .first()
      .evaluate((el) => Number.parseFloat(getComputedStyle(el).fontSize));
    expect(diagSourceSize).toBeGreaterThanOrEqual(12);

    await auditTypography(page, 'cm-lint-and-search-initial-theme');

    // Toggle theme and re-audit search panel + lint tooltip in opposite theme
    await page.getByTestId('theme-toggle-btn').click();
    await lintMarker.hover();
    await expect(lintTooltip).toBeVisible();
    await expect(searchPanel).toBeVisible();
    await auditTypography(page, 'cm-lint-and-search-opposite-theme');

    // Switch to narrow viewport -> still only 1 CodeEditor mounted
    await page.setViewportSize({ width: 500, height: 900 });
    await expect(page.getByTestId('layout-narrow')).toBeVisible();
    await page.getByTestId('narrow-tab-code').click();
    await expect(page.getByTestId('code-editor')).toHaveCount(1);

    expect(consoleErrors).toEqual([]);
  });

  test('triggers context-aware dot completion for arrays and grids with >= 12px typography', async ({
    page,
  }) => {
    const consoleErrors: string[] = [];
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => consoleErrors.push(err.message));

    await page.setViewportSize({ width: 1280, height: 680 });
    await page.goto('/harness.html?scenario=2026-day3');
    await expect(page.getByTestId('wasm-status')).toContainText('WASM готов');

    const editorContent = page.locator(
      '[data-testid="layout-wide"] [data-testid="code-editor"] .cm-content',
    );
    await editorContent.click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+A' : 'Control+A');

    // Insert exact snippet from user workflow, stopping right before the dot on `squares`
    const snippetPrefix = [
      '// AoC 2026 · Day 3',
      'common:',
      '    g = Grid(input(2026))',
      '',
      'part1:',
      '    pts = g.find_all("#")',
      '    squares = []',
      '',
      '    for cur in pts:',
      '        for corner in pts:',
      '            continue if cur == corner',
      '            delta = corner - cur',
      '            if delta[0] == delta[1]:',
      '                squares',
    ].join('\n');
    await page.keyboard.insertText(snippetPrefix);

    // Type `.` -> context-aware List completion must open automatically
    await page.keyboard.type('.');
    const menu = page.locator('.cm-tooltip-autocomplete');
    await expect(menu).toBeVisible();
    await expect(menu).toContainText('Список · List<?>');
    await expect(menu).toContainText('append');
    await expect(menu).toContainText('pop');
    await expect(menu).not.toContainText('find_all');
    await expect(menu).not.toContainText('lines');

    // Audit typography (>= 12px) while autocomplete dropdown & info panel are open
    await auditTypography(page, 'autocomplete-list-open');

    // Filter to `append` and accept with Enter -> inserts `append()` with cursor inside parens
    await page.keyboard.type('app');
    await expect(menu).not.toContainText('pop');
    await expect(menu.locator('[aria-selected="true"]')).toContainText('append');
    await page.keyboard.press('Enter');
    await expect(menu).toHaveCount(0);
    await page.keyboard.type('cur');
    await expect(editorContent).toContainText('squares.append(cur)');

    // Move to next line and type `g.` -> Grid properties & methods appear (no List methods)
    await page.keyboard.press('End');
    await page.keyboard.press('Enter');
    await page.keyboard.type('g.');
    await expect(menu).toBeVisible();
    await expect(menu).toContainText('Сетка · Grid');
    await expect(menu).toContainText('find_all');
    await expect(menu).toContainText('neighbors');
    await expect(menu).not.toContainText('append');
    await auditTypography(page, 'autocomplete-grid-open');

    expect(consoleErrors).toEqual([]);
  });

  test('unpacked Chrome MV3 extension loads cleanly and activates ONLY on adventofcode.com', async () => {
    const extDir = fileURLToPath(new URL('../../.output/chrome-mv3', import.meta.url));
    expect(existsSync(resolve(extDir, 'manifest.json')), 'Run wxt build before E2E').toBe(true);

    const userDataDir = mkdtempSync(resolve(tmpdir(), 'aoc-studio-mv3-'));
    const context = await chromium.launchPersistentContext(userDataDir, {
      channel: 'chromium',
      headless: true,
      args: [
        '--headless=new',
        `--disable-extensions-except=${extDir}`,
        `--load-extension=${extDir}`,
      ],
    });

    try {
      let [serviceWorker] = context.serviceWorkers();
      if (!serviceWorker) {
        serviceWorker = await context.waitForEvent('serviceworker', { timeout: 10_000 });
      }
      expect(serviceWorker.url()).toContain('background.js');

      const extId = new URL(serviceWorker.url()).host;

      // Verify `panel.html` boots WASM Worker cleanly under real MV3 `'wasm-unsafe-eval'` CSP
      const panelPage = await context.newPage();
      const panelErrors: string[] = [];
      panelPage.on('pageerror', (err) => panelErrors.push(err.message));
      await panelPage.goto(`chrome-extension://${extId}/panel.html`, {
        waitUntil: 'domcontentloaded',
      });
      await expect(panelPage.getByTestId('wasm-status')).toContainText('WASM готов');
      expect(panelErrors).toEqual([]);
      await panelPage.close();

      const page = await context.newPage();
      await page.route('https://adventofcode.com/events', async (route) => {
        await route.fulfill({
          status: 200,
          contentType: 'text/html',
          body: `<!doctype html><html><body><main>
            <div class="eventlist-event"><a href="/">[2026]</a> <span class="star-count"> 3*</span></div>
            <div class="eventlist-event"><a href="/2025">[2025]</a> <span class="star-count">24*</span></div>
            <div class="eventlist-event"><a href="/2024">[2024]</a> <span class="star-count">50*</span></div>
          </main></body></html>`,
        });
      });
      await page.route('https://adventofcode.com/2025', async (route) => {
        await route.fulfill({
          status: 200,
          contentType: 'text/html',
          body: `<!doctype html><html><body>
            <header><h1 class="title-event"><a href="/2025">2025</a></h1></header>
            <main><pre class="calendar">
              <a aria-label="Day 1, two stars" href="/2025/day/1" class="calendar-day1 calendar-verycomplete">1 **</a>
            </pre></main>
          </body></html>`,
        });
      });
      await page.route('https://adventofcode.com/2026', async (route) => {
        await route.fulfill({
          status: 200,
          contentType: 'text/html',
          body: `<!doctype html><html><body>
            <header><h1 class="title-event"><a href="/2026">2026</a></h1></header>
            <main><pre class="calendar">
              <a aria-label="Day 1, two stars" href="/2026/day/1" class="calendar-day1 calendar-verycomplete">1 **</a>
              <a aria-label="Day 2, one star" href="/2026/day/2" class="calendar-day2 calendar-complete">2 *</a>
              <a aria-label="Day 3" href="/2026/day/3" class="calendar-day3">3</a>
              <span aria-label="Day 4" class="calendar-day4">4</span>
            </pre></main>
          </body></html>`,
        });
      });
      let submittedPostBody = '';
      await page.route('https://adventofcode.com/2026/day/3/answer', async (route) => {
        submittedPostBody = route.request().postData() ?? '';
        await route.fulfill({
          status: 200,
          contentType: 'text/html',
          body: `<!doctype html><html><body><main><article>
            <p>That's not the right answer; your answer is too high. <a href="/2026/day/3">[Return to Day 3]</a></p>
          </article></main></body></html>`,
        });
      });
      await page.route('https://adventofcode.com/2026/day/3', async (route) => {
        await route.fulfill({
          status: 200,
          contentType: 'text/html',
          body: `<!doctype html><html><body>
            <header><h1 class="title-event"><a href="/2026">2026</a></h1></header>
            <main>
              <article class="day-desc"><h2>--- Day 3: Test ---</h2><p>Find the total.</p></article>
              <form method="post" action="3/answer">
                <input type="hidden" name="level" value="1" />
                <p>Answer: <input type="text" name="answer" /> <input type="submit" value="[Submit]" /></p>
              </form>
            </main>
          </body></html>`,
        });
      });
      await page.route('https://adventofcode.com/2026/day/1', async (route) => {
        await route.fulfill({
          status: 200,
          contentType: 'text/html',
          body: `<!doctype html><html><body>
            <header><h1 class="title-event"><a href="/2026">2026</a></h1></header>
            <main><article class="day-desc"><h2>--- Day 1: Dusty Shed ---</h2><p>Multiply the three values.</p></article></main>
          </body></html>`,
        });
      });

      await page.goto('https://adventofcode.com/2026/day/3', { waitUntil: 'domcontentloaded' });
      await expect(page.locator('html')).toHaveAttribute('data-aoc-studio-active', 'true');
      await expect(page.locator('[data-aoc-block-id="2026-3-p1-b0"]')).toBeVisible();

      // Verify real MV3 background + content script calendar fetch, year fetch, answer submit & tab navigation
      const aocTabId = await serviceWorker.evaluate(async () => {
        const tabs = await chrome.tabs.query({ url: 'https://adventofcode.com/*' });
        return tabs[0]?.id ?? -1;
      });
      expect(aocTabId).toBeGreaterThanOrEqual(0);

      const extHelperPage = await context.newPage();
      await extHelperPage.goto(`chrome-extension://${extId}/panel.html`, {
        waitUntil: 'domcontentloaded',
      });

      const fetchedYears = await extHelperPage.evaluate(async (tabId) => {
        return chrome.runtime.sendMessage({
          type: 'PANEL_RELAY',
          tabId,
          payload: { type: 'AOC_FETCH_AVAILABLE_YEARS' },
        });
      }, aocTabId);
      expect(fetchedYears).toEqual({
        ok: true,
        data: {
          hasEventsList: true,
          years: [
            { year: 2026, maxDays: 12, maxStars: 24, stars: 3 },
            { year: 2025, maxDays: 12, maxStars: 24, stars: 24 },
            { year: 2024, maxDays: 25, maxStars: 50, stars: 50 },
          ],
        },
      });

      const fetchedCalendar = await extHelperPage.evaluate(async (tabId) => {
        return chrome.runtime.sendMessage({
          type: 'PANEL_RELAY',
          tabId,
          payload: { type: 'AOC_FETCH_AVAILABLE_DAYS', year: 2026 },
        });
      }, aocTabId);
      expect(fetchedCalendar).toEqual({
        ok: true,
        data: {
          hasCalendar: true,
          days: [
            { day: 1, stars: 2 },
            { day: 2, stars: 1 },
            { day: 3, stars: 0 },
          ],
        },
      });

      // Wrong-day submission guard (NEW-D2): must reject before issuing any POST!
      const wrongDaySubmit = await extHelperPage.evaluate(async (tabId) => {
        return chrome.runtime.sendMessage({
          type: 'PANEL_RELAY',
          tabId,
          payload: { type: 'AOC_SUBMIT_ANSWER', year: 2026, day: 4, part: 1, value: '999' },
        });
      }, aocTabId);
      expect(wrongDaySubmit.ok).toBe(true);
      expect(wrongDaySubmit.data.ok).toBe(false);
      expect(submittedPostBody).toBe('');

      // Real POST answer submission through MV3 content script (matching year & day)
      const submitRes = await extHelperPage.evaluate(async (tabId) => {
        return chrome.runtime.sendMessage({
          type: 'PANEL_RELAY',
          tabId,
          payload: { type: 'AOC_SUBMIT_ANSWER', year: 2026, day: 3, part: 1, value: '999' },
        });
      }, aocTabId);
      expect(submittedPostBody).toBe('level=1&answer=999');
      expect(submitRes).toEqual({
        ok: true,
        data: {
          ok: true,
          verdict: 'too-high',
          message: "That's not the right answer; your answer is too high.",
        },
      });

      // Invalid day (> 12 in 2026) must be rejected cleanly
      const invalidNav = await extHelperPage.evaluate(async (tabId) => {
        return chrome.runtime.sendMessage({
          type: 'PANEL_NAVIGATE_DAY',
          tabId,
          year: 2026,
          day: 13,
        });
      }, aocTabId);
      expect(invalidNav.ok).toBe(false);

      // Valid day navigation changes the actual adventofcode.com tab URL & DOM
      const validNav = await extHelperPage.evaluate(async (tabId) => {
        return chrome.runtime.sendMessage({
          type: 'PANEL_NAVIGATE_DAY',
          tabId,
          year: 2026,
          day: 1,
        });
      }, aocTabId);
      expect(validNav).toEqual({
        ok: true,
        data: { url: 'https://adventofcode.com/2026/day/1' },
      });

      await expect(page).toHaveURL('https://adventofcode.com/2026/day/1');
      await expect(page.locator('h2')).toContainText('Day 1: Dusty Shed');
      await expect(page.locator('html')).toHaveAttribute('data-aoc-studio-active', 'true');
      await expect(page.locator('[data-aoc-block-id="2026-1-p1-b0"]')).toBeVisible();

      // Valid year navigation changes the actual adventofcode.com tab URL to /2025
      const yearNav = await extHelperPage.evaluate(async (tabId) => {
        return chrome.runtime.sendMessage({
          type: 'PANEL_NAVIGATE_YEAR',
          tabId,
          year: 2025,
        });
      }, aocTabId);
      expect(yearNav).toEqual({
        ok: true,
        data: { url: 'https://adventofcode.com/2025' },
      });
      await expect(page).toHaveURL('https://adventofcode.com/2025');
      await expect(page.locator('html')).toHaveAttribute('data-aoc-studio-active', 'true');
      await extHelperPage.close();

      // Verify zero content-script injection on non-AoC sites
      await page.route('https://example.com/', async (route) => {
        await route.fulfill({
          status: 200,
          contentType: 'text/html',
          body: '<!doctype html><html><body><h1>Example</h1></body></html>',
        });
      });
      await page.goto('https://example.com/', { waitUntil: 'domcontentloaded' });
      const activeOnExample = await page.locator('html').getAttribute('data-aoc-studio-active');
      expect(activeOnExample).toBeNull();
    } finally {
      await context.close();
      rmSync(userDataDir, { recursive: true, force: true });
    }
  });

  test('executes use vis program in live WASM Worker, renders multi-tab 2D animation stage, steps timeline, and passes >= 12px typography & WCAG AA contrast', async ({
    page,
  }) => {
    const consoleErrors: string[] = [];
    page.on('console', (msg) => {
      if (msg.type() === 'error') consoleErrors.push(msg.text());
    });
    page.on('pageerror', (err) => consoleErrors.push(err.message));

    await page.setViewportSize({ width: 1360, height: 820 });
    await page.goto('/harness.html?scenario=2026-day3');
    await expect(page.getByTestId('wasm-status')).toContainText('WASM готов');

    await page.evaluate((text) => {
      (
        window as unknown as {
          __AOC_STUDIO_HARNESS__: { setPersonalInput: (v: string) => void };
        }
      ).__AOC_STUDIO_HARNESS__.setPersonalInput(text);
    }, [
      'SHOVEL is at 13156,13841',
      'KJB is at 18842,13729',
      'WNMBTQ is at 19162,13687',
      'JDK is between KJB and WNMBTQ',
      'SJCVG is -165,+26 from JDK',
      'QJM is -131,+8 from SJCVG',
      'QRVB is +54,+10 from QJM',
      'X is -39,+224 from QRVB',
    ].join('\n'));

    const wide = page.locator('[data-testid="layout-wide"]');
    const editorContent = wide.locator('[data-testid="code-editor"] .cm-content');
    await editorContent.click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+A' : 'Control+A');
    await page.keyboard.insertText(
      [
        'use vis',
        '',
        'common:',
        '    pivots = {}',
        '    for line in input().lines():',
        '        match line:',
        '            parse("{word} is at {float},{float}", (id, x, y)) => add_eq({id: 1.0, "~x": x, "~y": y})',
        '            parse("{word} is {float},{float} from {word}", (id, dx, dy, src)) => add_eq({id: 1.0, src: -1.0, "~x": dx, "~y": dy})',
        '            parse("{word} is between {word} and {word}", (id, a, b)) => add_eq({id: 2.0, a: -1.0, b: -1.0})',
        '    fn add_eq(row):',
        '        for k in row:',
        '            if k in pivots: elim(row, k, pivots[k])',
        '        return if len(row) == 0',
        '        c = row.keys()[0]',
        '        return if c[0] == "~"',
        '        f = row.pop(c)',
        '        row = {k: v / f for k, v in row if abs(v) > 1e-9}',
        '        for p in pivots:',
        '            if c in pivots[p]: elim(pivots[p], c, row)',
        '        pivots[c] = row',
        '    fn elim(row, k, other):',
        '        f = row.pop(k)',
        '        for m, v in other:',
        '            row[m, default=0.0] -= f * v',
        '            row.pop(m) if abs(row[m]) < 1e-9',
        '    fn pt(id):',
        '        return (pivots[id]["~x", default=0.0], pivots[id]["~y", default=0.0])',
        '    fn loc(id):',
        '        p = pt(id)',
        '        return [round(p[0]), round(p[1])].join(",")',
        '',
        'part1:',
        '    print(loc("SHOVEL"))',
        '',
        'part2:',
        '    print(loc("X"))',
        '    vis.title("X Location")',
        '    vis.scene("Цепочка к X", scale="1:1")',
        '    vis.point(pt("KJB"), label="KJB", group="Опорные", color="orange")',
        '    vis.point(pt("WNMBTQ"), label="WNMBTQ", group="Опорные", color="orange")',
        '    vis.midpoint(pt("KJB"), pt("WNMBTQ"), pt("JDK"), label="1: середина", color="amber")',
        '    vis.point(pt("JDK"), label="JDK", group="Шаги 1–5", color="amber")',
        '    vis.step("Шаг 1: JDK is between KJB and WNMBTQ", ms=80)',
        '    vis.arrow(pt("JDK"), pt("SJCVG"), label="2: -165, +26", color="amber", curve=0.35)',
        '    vis.point(pt("SJCVG"), label="SJCVG", group="Шаги 1–5", color="amber")',
        '    vis.step("Шаг 2: SJCVG = JDK + (-165, +26)", ms=80)',
        '    vis.arrow(pt("QRVB"), pt("X"), label="5: -39, +224", color="red")',
        '    vis.point(pt("X"), label="X", group="Точка X", color="red", target=true, axes=true)',
        '    vis.step("Шаг 3: X = (18726, 13976)", ms=80)',
        '    vis.scene("SHOVEL ↔ X", scale="1:1")',
        '    vis.point(pt("SHOVEL"), label="SHOVEL", group="SHOVEL", color="emerald", coords=true)',
        '    vis.point(pt("X"), label="X", group="X", color="red", target=true, axes=true)',
        '    vis.measure(pt("SHOVEL"), pt("X"))',
        '',
      ].join('\n'),
    );

    await wide.getByTestId('run-personal-btn').click();
    await expect(wide.getByTestId('personal-part1')).toContainText('13156,13841');

    // Visualization stage auto-opens in the bottom dock
    const stage = wide.getByTestId('vis-stage-pane');
    await expect(stage).toBeVisible();
    await expect(stage.getByTestId('vis-title-text')).toHaveText('X Location');
    await expect(stage.getByTestId('vis-scene-tab-0')).toHaveText('Цепочка к X');
    await expect(stage.getByTestId('vis-scene-tab-1')).toHaveText('SHOVEL ↔ X');
    await expect(stage.getByTestId('vis-step-indicator')).toHaveText('Шаг 3/3');

    await auditWhiteTextContrast(
      page,
      '[data-testid="layout-wide"] [data-testid="vis-scene-tab-0"]',
      'vis-scene-tab-0',
    );
    await auditTypography(page, 'vis-stage-docked');

    // Step backward and test maximize toggle + Escape restore
    await stage.getByTestId('vis-step-prev').click();
    await expect(stage.getByTestId('vis-step-indicator')).toHaveText('Шаг 2/3');

    await stage.getByTestId('vis-maximize-btn').click();
    await expect(wide.getByTestId('playground-editor-slot')).toBeHidden();
    await auditTypography(page, 'vis-stage-maximized');

    // Switch to static overview tab -> stepper hides automatically
    await stage.getByTestId('vis-scene-tab-1').click();
    await expect(stage.getByTestId('vis-stepper-controls')).toHaveCount(0);
    await auditTypography(page, 'vis-stage-overview-tab');

    await page.keyboard.press('Escape');
    await expect(wide.getByTestId('playground-editor-slot')).toBeVisible();

    expect(consoleErrors).toEqual([]);
  });
  test('renders bounded dense charts, interval tracks and graph steps in live WASM', async ({ page }, testInfo) => {
    await page.setViewportSize({ width: 1360, height: 820 });
    await page.goto('/harness.html?scenario=2026-day3');
    await expect(page.getByTestId('wasm-status')).toContainText('WASM готов');
    await page.evaluate(() => {
      (window as unknown as { __AOC_STUDIO_HARNESS__: { setPersonalInput(v: string): void } })
        .__AOC_STUDIO_HARNESS__.setPersonalInput('1');
    });
    const wide = page.getByTestId('layout-wide');
    await wide.locator('[data-testid="code-editor"] .cm-content').click();
    await page.keyboard.press(process.platform === 'darwin' ? 'Meta+A' : 'Control+A');
    await page.keyboard.insertText([
      'use vis',
      'part1:',
      '    vis.title("Измерения маршрута")',
      '    vis.scene("Высоты", kind="chart")',
      '    vis.chart([abs(50000 - i) for i in range(100000)], kind="line", label="Высота")',
      '    vis.scene("Отрезки", kind="chart")',
      '    vis.intervals([(9, 2), (15, 25)], track=0, label="Подъём")',
      '    vis.intervals([(4, 10), (18, 30)], track=1, label="Спуск", color="green")',
      '    vis.scene("Маршрут", kind="graph")',
      '    vis.graph([("A", "B"), ("B", "C")], directed=true, layout="force")',
      '    vis.step("Исходный путь")',
      '    vis.edge("C", "A", directed=true, color="red")',
      '    vis.step("Обратное ребро")',
      '    print(1)',
    ].join('\n'));
    await wide.getByTestId('run-personal-btn').click();
    const stage = wide.getByTestId('vis-stage-pane');
    await expect(stage.getByTestId('vis-title-text')).toHaveText('Измерения маршрута');
    await stage.getByTestId('vis-maximize-btn').click();
    const chart = stage.getByTestId('vis-chart-1d');
    const points = chart.locator('circle');
    const count = await points.count();
    expect(count).toBeGreaterThan(1);
    expect(count).toBeLessThanOrEqual(1200);
    await points.last().hover();
    await expect(chart.getByTestId('vis-chart-tooltip')).toContainText('Высота');
    await stage.screenshot({ path: testInfo.outputPath('dense-chart.png') });
    await stage.getByTestId('vis-scene-tab-1').click();
    await expect(chart.getByTestId('vis-interval-span')).toHaveCount(4);
    await chart.getByTestId('vis-interval-span').first().hover();
    await expect(chart.getByTestId('vis-chart-tooltip')).toContainText('[2 .. 9]');
    await stage.screenshot({ path: testInfo.outputPath('intervals.png') });
    await stage.getByTestId('vis-scene-tab-2').click();
    await expect(stage.getByTestId('vis-step-indicator')).toHaveText('Шаг 2/2');
    await stage.getByTestId('vis-step-prev').click();
    await expect(stage.getByTestId('vis-step-indicator')).toHaveText('Шаг 1/2');
    await stage.screenshot({ path: testInfo.outputPath('graph-step-1.png') });
    await stage.getByTestId('vis-step-next').click();
    await expect(stage.getByTestId('vis-step-indicator')).toHaveText('Шаг 2/2');
    await stage.screenshot({ path: testInfo.outputPath('graph-step-2.png') });
    await page.keyboard.press('Escape');
    await expect(wide.getByTestId('playground-editor-slot')).toBeVisible();
  });

});
