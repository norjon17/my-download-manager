import { expect, test as base, type Page } from '@playwright/test';

// Main window against the mock backend (app/src/api/mock.ts): it seeds downloads and ticks at 4 Hz.

/** Every test also fails on an uncaught error in the page (React unmounts the whole tree on one). */
const test = base.extend({
  page: async ({ page }, use) => {
    const errors: string[] = [];
    page.on('pageerror', (e) => errors.push(e.message));
    await use(page);
    expect(errors, 'uncaught page errors').toEqual([]);
  },
});

const grid = (page: Page) => page.getByRole('grid', { name: 'Downloads' });
const row = (page: Page, name: string) => grid(page).getByRole('row').filter({ hasText: name });

async function openApp(page: Page, path = '/') {
  await page.goto(path);
  await expect(page.getByRole('heading', { name: 'All downloads' })).toBeVisible();
  await expect(grid(page).getByRole('row').first()).toBeVisible();
}

async function command(page: Page, text: string) {
  await page.keyboard.press('ControlOrMeta+k');
  const input = page.getByRole('combobox', { name: 'Search or paste a link' });
  await input.fill(text);
  await input.press('Enter');
}

test('add a link from the command bar, then pause and resume it', async ({ page }) => {
  await openApp(page);
  await command(page, 'https://example.org/e2e/e2e-sample.iso');

  const start = page.getByRole('button', { name: 'Start download' });
  await expect(page.getByRole('heading', { name: 'New download' })).toBeVisible();
  await expect(start).toBeEnabled(); // enabled once the (mock) probe answers
  await start.click();

  const r = row(page, 'e2e-sample.iso');
  await expect(r).toBeVisible();
  await expect(r).toContainText(/Downloading|Queued/);

  await r.click();
  await page.getByRole('button', { name: 'Pause', exact: true }).click();
  await expect(r).toContainText('Paused');

  await page.getByRole('button', { name: 'Resume', exact: true }).click();
  await expect(r).toContainText(/Downloading|Queued/);
});

test('command bar: arrow keys move the selection and Enter runs it', async ({ page }) => {
  await openApp(page);
  await page.keyboard.press('ControlOrMeta+k');
  const input = page.getByRole('combobox', { name: 'Search or paste a link' });
  await input.fill('https://example.org/e2e/keys.zip');
  const options = page.getByRole('option');
  await expect(options.first()).toHaveAttribute('aria-selected', 'true');
  await input.press('ArrowDown');
  await expect(options.nth(1)).toHaveAttribute('aria-selected', 'true');
  await input.press('ArrowUp');
  await expect(options.first()).toHaveAttribute('aria-selected', 'true');
  await input.press('Enter');
  await expect(page.getByRole('heading', { name: 'New download' })).toBeVisible();
});

test('settings: switching to the light theme applies and persists', async ({ page }) => {
  await openApp(page);
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  await expect(page.getByRole('heading', { name: 'Appearance' })).toBeVisible();

  const light = page.getByRole('region', { name: 'Theme' }).getByRole('button', { name: /^Light/ });
  await light.click();
  await expect(light).toHaveAttribute('aria-pressed', 'true');
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');

  await page.reload(); // the mock keeps settings in localStorage, like the core keeps them in SQLite
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light');
});

// The mock's seed already holds one product-photos-2026.zip, so these count rows.
const CAPTURED = 'product-photos-2026.zip';

test('browser capture opens the capture dialog and adds the file', async ({ page }) => {
  await openApp(page);
  const before = await row(page, CAPTURED).count();
  await command(page, 'Simulate browser capture');

  await expect(page.getByRole('heading', { name: 'Download file info' })).toBeVisible();
  await expect(page.getByText(/From Chrome · files\.team-drive\.net/)).toBeVisible();
  await page.getByRole('button', { name: 'Start download' }).click();

  await expect(page.getByRole('heading', { name: 'Download file info' })).toBeHidden();
  await expect(row(page, CAPTURED)).toHaveCount(before + 1);
});

test('declining a capture adds nothing', async ({ page }) => {
  await openApp(page);
  const before = await row(page, CAPTURED).count();
  await command(page, 'Simulate browser capture');
  await page.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('heading', { name: 'Download file info' })).toBeHidden();
  await page.waitForTimeout(500); // a wrongly added row would arrive with the next mock event
  await expect(row(page, CAPTURED)).toHaveCount(before);
});

test('?solid=1 forces the Solid fallback: no blur anywhere', async ({ page }) => {
  const blurred = () =>
    page.evaluate(() =>
      [...document.querySelectorAll('.glass, .glass-strong')].filter((e) => {
        const f = getComputedStyle(e).backdropFilter;
        return f && f !== 'none';
      }).length,
    );

  await openApp(page);
  expect(await blurred()).toBeGreaterThan(0); // Liquid by default

  await openApp(page, '/?solid=1');
  await expect(page.locator('html')).toHaveAttribute('data-solid', '');
  expect(await blurred()).toBe(0);
});

test('10,000 downloads: the virtualised table keeps the DOM small and renders fast', async ({ page }) => {
  await openApp(page);
  // Same module URL as the app's own import, so this is the app's store instance.
  const ms = await page.evaluate(async () => {
    const { useDownloads } = await import('/src/store/downloads.ts' as string);
    const items = useDownloads.getState().items as Record<number, Record<string, unknown>>;
    const proto = Object.values(items)[0];
    const list = Array.from({ length: 10_000 }, (_, i) => ({
      ...proto, id: 100_000 + i, fileName: `bulk-${i}.bin`, status: 'paused', segments: [], addedAt: i,
    }));
    const t = performance.now();
    useDownloads.getState().setAll(list);
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
    return performance.now() - t;
  });
  await expect(row(page, 'bulk-').first()).toBeVisible();
  const rows = await grid(page).getByRole('row').count();
  expect(rows).toBeLessThan(100);
  expect(ms).toBeLessThan(1500);

  // Scrolling to the end renders the last rows, still without growing the DOM.
  await grid(page).evaluate((g) => {
    const s = [g, ...g.querySelectorAll('*')].find((e) => e.scrollHeight > e.clientHeight + 10) as HTMLElement;
    s.scrollTop = s.scrollHeight;
  });
  await expect(row(page, 'bulk-0.bin')).toBeVisible();
  expect(await grid(page).getByRole('row').count()).toBeLessThan(100);
});
