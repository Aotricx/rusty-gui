// Run with a draft docs build and the release parts in assets/rt.
// Playwright serves only files from that build. No site or account is needed.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE || 'playwright-core');
const site = process.argv[2] || '.private/site';
const browser = await chromium.launch({ args: ['--use-mock-keychain'] });
try {
    const page = await browser.newPage({ reducedMotion: 'reduce' });
    page.setDefaultTimeout(8000);
    const downloads = [];
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.addInitScript(() => Object.defineProperty(navigator, 'connection', { value: { saveData: true } }));
    let fail;
    await page.route('**/*', async route => {
        const path = new URL(route.request().url()).pathname;
        if (path.endsWith('.wasm')) downloads.push(path.split('/').pop());
        if (fail && path.endsWith(fail)) return route.fulfill({ status: 503 });
        const file = join(site, path, path.endsWith('/') ? 'index.html' : '');
        try {
            await route.fulfill({ path: file });
        } catch {
            await route.abort();
        }
    });
    const stage = page.locator('[data-gallery]');
    const tabs = stage.getByRole('tablist', { name: 'Gallery sections' });
    const selected = name => tabs.getByRole('tab', { name, exact: true, selected: true }).waitFor({ state: 'attached' });
    const press = locator => locator.evaluate(control => control.click());
    const click = name => press(tabs.getByRole('tab', { name, exact: true }));
    await page.goto('https://example.test/gallery/?section=controls');
    await stage.locator('canvas').waitFor();
    assert.deepEqual(downloads, ['gallery-base.wasm']);
    await selected(/^(Controls|Input)$/);
    const alerts = stage.getByRole('checkbox', { name: 'Alerts' });
    await press(alerts);
    await click(/^(Themes|Style)$/);
    await selected(/^(Themes|Style)$/);
    const choice = name => stage.getByRole('radio', { name, exact: true });
    for (const name of ['Ember', 'Circle', 'Compact', 'Dark']) await press(choice(name));
    fail = 'gallery-shows.wasm';
    await click(/^(Charts|Plots)$/);
    const retry = stage.getByRole('button', { name: 'Retry' });
    await retry.waitFor();
    await selected(/^(Themes|Style)$/);
    assert.equal(await stage.locator('.rg-tree').count(), 1);
    fail = null;
    await retry.click();
    await selected(/^(Charts|Plots)$/);
    await stage.getByRole('button', { name: 'Light mode' }).waitFor({ state: 'attached' });
    assert.equal(new URL(page.url()).searchParams.get('section'), 'charts');
    await page.goBack();
    await selected(/^(Themes|Style)$/);
    for (const name of ['Ember', 'Circle', 'Compact', 'Dark'])
        assert.equal(await choice(name).getAttribute('aria-checked'), 'true', name);
    await page.goBack();
    await selected(/^(Controls|Input)$/);
    assert.equal(await alerts.getAttribute('aria-checked'), 'false');
    await page.goForward();
    await selected(/^(Themes|Style)$/);
    await page.goForward();
    await selected(/^(Charts|Plots)$/);
    assert.deepEqual(downloads, ['gallery-base.wasm', 'gallery-shows.wasm', 'gallery-shows.wasm']);
    assert.deepEqual(errors, []);
} finally {
    await browser.close();
}
