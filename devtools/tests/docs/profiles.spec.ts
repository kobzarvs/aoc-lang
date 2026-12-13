import { expect, test } from '@playwright/test';

for (const [view, url, selector] of [
  ['home', './', '[data-aoc-playground]'],
  ['ide', 'playground/?preset=tour-parse', '[data-aoc-ide]'],
] as const) {
  test(view + ' switches projects with profiles and keeps edits', async ({ page }, info) => {
    const errors: string[] = [];
    page.on('pageerror', e => errors.push(e.message));
    page.on('response', r => { if (r.status() >= 400) errors.push(r.url()); });
    await page.goto(url);
    const editor = page.locator(selector);
    const role = (id: string) => editor.locator('[data-role="' + id + '"]');
    const profile = (name: string) => editor.locator('[data-profile="' + name + '"]');
    const code = role('code-input');
    const presets: {id: string; profile?: string; code: string; input: string}[] =
      JSON.parse(await role('presets-json').innerText());
    const success = async () => {
      await expect(role('status-dot')).toHaveAttribute('data-state', 'ok');
      await expect(role('diagnostics')).toBeHidden();
      await expect(role('runtime-error')).toBeHidden();
    };
    const shot = async (label: string) => {
      await editor.screenshot({path: info.outputPath(view + '-' + label + '.png')});
    };
    await expect(role('preset-select')).toHaveValue('tour-parse');
    if (view === 'ide') await success();
    await expect(code).toHaveValue(/^common:/);
    await shot('aoc');
    await profile('core').click();
    await expect(code).toHaveValue(/fn main\(\):/);
    await success();
    await expect(role('part2-box')).toBeHidden();
    await expect(role('part1-out')).toContainText('move -> 7');
    await expect(role('entry-tab-label')).toHaveText('main.aoc');
    await expect(role('part1-label')).toHaveText('main() · stdout');
    const width = await role('parts-grid').evaluate(el => el.clientWidth);
    expect(await role('part1-box').evaluate(el => el.getBoundingClientRect().width)).toBeGreaterThan(width * 0.9);
    await shot('core');
    await profile('aoc').focus();
    await page.keyboard.press('Enter');
    await success();
    await expect(role('preset-select')).toHaveValue('tour-parse');
    await expect(role('part2-out')).toContainText('16');
    const edited = (await code.inputValue()) + '\n// draft';
    await code.fill(edited);
    await profile('core').click();
    await role('preset-select').selectOption('core-multifile-import');
    await success();
    await expect(role('part1-out')).toContainText('19');
    const moduleTab = role('mod-tabs').getByText('math_util.aoc', { exact: false }).first();
    await expect(moduleTab).toHaveCSS('font-family', await role('entry-tab-label').evaluate(el => getComputedStyle(el).fontFamily));
    await moduleTab.click();
    const moduleCode = (await code.inputValue()).replace('SCALE: int = 10', 'SCALE: int = 11');
    await code.fill(moduleCode);
    await profile('aoc').click();
    await expect(code).toHaveValue(edited);
    await success();
    await profile('core').click();
    await expect(role('preset-select')).toHaveValue('core-multifile-import');
    await success();
    await expect(role('part1-out')).toContainText('110');
    await shot('modules');
    await moduleTab.click();
    await expect(code).toHaveValue(moduleCode);
    for (const preset of presets) {
      await role('preset-select').selectOption(preset.id);
      await expect(profile(preset.profile ?? 'aoc')).toHaveAttribute('aria-pressed', 'true');
      await expect(code).toHaveValue(preset.code);
      await expect(role('puzzle-input')).toHaveValue(preset.input);
      await success();
    }
    await code.fill('common:');
    await expect(role('parts-grid')).toBeHidden();
    await profile('core').click();
    await success();
    await expect(role('part2-box')).toBeHidden();
    expect(errors).toEqual([]);
  });
}
