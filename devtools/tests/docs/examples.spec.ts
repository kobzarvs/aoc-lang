import { readdirSync } from 'node:fs';
import { expect, test } from '@playwright/test';

const pages = readdirSync('../docs/dist', { recursive: true, encoding: 'utf8' })
  .filter(file => /(^|\/)index\.html$/.test(file))
  .map(file => './' + file.slice(0, -'index.html'.length));

test('documentation links resolve and embedded examples run', async ({ page, baseURL }, info) => {
  test.setTimeout(180_000);
  const errors: string[] = [];
  const anchors = new Map<string, Set<string>>();
  const links: { from: string; href: string }[] = [];
  page.on('pageerror', e => errors.push(e.message));
  page.on('response', r => { if (r.status() >= 400) errors.push(r.url()); });
  let count = 0;
  for (const path of pages) {
    await page.goto(path);
    const from = page.url();
    anchors.set(from, new Set(await page.locator('[id]').evaluateAll(nodes => nodes.map(n => n.id))));
    for (const href of await page.locator('a[href]').evaluateAll(nodes => nodes.map(n => (n as HTMLAnchorElement).href))) {
      if (href.startsWith(new URL(baseURL!).origin)) links.push({ from, href });
    }
    const examples = page.locator('[data-aoc-try]');
    for (const example of await examples.all()) {
      // Some examples are in inactive tabs.
      await example.locator('[data-role="run-inline-btn"]').evaluate((el: HTMLElement) => el.click());
      await expect(example.locator('[data-role="status-dot"]'), from).toHaveAttribute('data-state', 'ok');
      count++;
      if (path === './reference/builtins/') {
        await expect(example.locator('[data-role="part1-out"]')).toHaveText('10.0 5.0 true\n2.0 4.0');
        await example.screenshot({path: info.outputPath('math-core.png')});
      }
    }
  }
  for (const { from, href } of links) {
    const url = new URL(href);
    const id = decodeURIComponent(url.hash.slice(1));
    url.hash = '';
    url.search = '';
    const ids = anchors.get(url.href);
    // Playground fragments carry editor state instead of a heading ID.
    if (url.href === new URL('playground/', baseURL).href && id.startsWith('code=')) {
      const params = new URLSearchParams(new URL(href).hash.slice(1));
      await page.goto(href);
      const ide = page.locator('[data-aoc-ide]');
      await expect(ide.locator('[data-role="code-input"]')).toHaveValue(
        Buffer.from(params.get('code')!, 'base64url').toString('utf8'),
      );
      const profile = params.get('profile') ?? 'aoc';
      await expect(ide.locator('[data-profile="' + profile + '"]')).toHaveAttribute('aria-pressed', 'true');
      await expect(ide.locator('[data-role="status-dot"]')).toHaveAttribute('data-state', 'ok');
      await page.goto('about:blank');
      continue;
    }
    if (!ids || (id && !ids.has(id))) errors.push(from + ' → ' + href);
  }
  console.log(pages.length, 'pages,', count, 'examples,', links.length, 'internal links');
  expect(count).toBeGreaterThan(0);
  expect([...new Set(errors)]).toEqual([]);
});

test('documented i64 addition wraps in AoC and fails in Core', async ({ page }) => {
  await page.goto('./');
  const role = (id: string) => page.locator('[data-aoc-playground] [data-role="' + id + '"]');
  const addition = '    x = 9223372036854775807\n    print(x + 1)';
  await role('code-input').fill('part1:\n' + addition);
  await role('run-btn').click();
  await expect(role('part1-out')).toContainText('-9223372036854775808');
  await page.locator('[data-aoc-playground] [data-profile="core"]').click();
  await expect(role('status-dot')).toHaveAttribute('data-state', 'ok');
  await role('code-input').fill('fn main():\n' + addition);
  await role('run-btn').click();
  await expect(role('runtime-error')).toContainText('переполнение целого числа');
});
