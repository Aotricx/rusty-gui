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
    await page.addInitScript(() => {
        Object.defineProperty(navigator, 'connection', { value: { saveData: true } });
        window.requestIdleCallback = callback => { window.idle = callback; };
    });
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
    await page.evaluate(() => window.idle());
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
    const bounds = await retry.boundingBox();
    const canvas = await stage.locator('canvas').boundingBox();
    assert.ok(bounds.y >= canvas.y + canvas.height && bounds.height >= 44, 'Retry leaves controls usable');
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
    // At a boundary, the keyboard and the screen reader stay on the new tab.
    await page.goto('https://example.test/gallery/?section=browser');
    await stage.locator('canvas').focus();
    await page.keyboard.press('Tab');
    await tabs.locator('[aria-selected=true]:focus').waitFor({ state: 'attached' });
    await page.keyboard.press('ArrowRight');
    await selected(/^(Pals|Characters)$/);
    await tabs.locator('[aria-selected=true]:focus').waitFor({ state: 'attached' });
    await page.keyboard.press('ArrowLeft');
    await selected(/^(Tree|Browser)$/);

    // A direct link to the data tools needs only their part. A schedule
    // change reaches the browser's live region, even if it moves other tasks.
    downloads.length = 0;
    await page.goto('https://example.test/gallery/?section=desks');
    await selected(/^(Data tools|Tools)$/);
    assert.deepEqual(downloads, ['gallery-desks.wasm']);
    await stage.locator('canvas').focus();
    // Tab past the gallery tabs, theme switch and grid. Revealing the
    // planner moves the previous control out of the visible tree.
    for (let i = 0; i < 3; i++) await page.keyboard.press('Tab');
    await stage.locator('[aria-label*="Walnut shelving"]:focus').waitFor({ state: 'attached' });
    await page.keyboard.press('Tab');
    const news = stage.locator('[aria-live=polite]');
    await news.getByText(/Studio build.*2027-04-01/).waitFor({ state: 'attached' });
    await page.keyboard.press('ArrowDown');
    await stage.getByRole('button', { name: 'Move Survey', pressed: true }).waitFor({ state: 'attached' });
    await page.keyboard.press('ArrowRight');
    await news.getByText(/Survey.*2027-04-02/).waitFor({ state: 'attached' });
    await click(/^(Controls|Input)$/);
    await selected(/^(Controls|Input)$/);
    await page.goBack();
    await selected(/^(Data tools|Tools)$/);
    assert.deepEqual(downloads, ['gallery-desks.wasm', 'gallery-base.wasm']);

    // A shelf link should skip both the default tab and the other Glance part.
    downloads.length = 0;
    await page.goto('https://example.test/gallery/?section=glance-music');
    const shelves = stage.getByRole('tablist', { name: 'Glance cards' });
    await shelves.getByRole('tab', { name: 'Music', selected: true }).waitFor({ state: 'attached' });
    assert.deepEqual(downloads, ['gallery-feeds.wasm']);
    await press(shelves.getByRole('tab', { name: 'Travel' }));
    await shelves.getByRole('tab', { name: 'Travel', selected: true }).waitFor({ state: 'attached' });
    await page.goBack();
    await shelves.getByRole('tab', { name: 'Music', selected: true }).waitFor({ state: 'attached' });
    assert.deepEqual(downloads, ['gallery-feeds.wasm', 'gallery-cards.wasm']);
    await page.goto('https://example.test/gallery/?section=controls');
    await selected(/^(Controls|Input)$/);
    const prepared = page.waitForRequest('**/gallery-shows.wasm');
    await page.evaluate(() => {
        navigator.connection.saveData = false;
        window.idle();
    });
    await prepared;
    await page.evaluate(() => { navigator.connection.saveData = true; });

    // A request that never finishes must not trap the visitor on a loading screen.
    await page.clock.install();
    let stalled;
    await page.route('**/gallery-tools.wasm', route => { stalled = route; }, { times: 1 });
    const pending = page.waitForRequest('**/gallery-tools.wasm');
    await click(/^(Film studio|Film)$/);
    await pending;
    await page.clock.fastForward(8001);
    await retry.waitFor();
    await selected(/^(Controls|Input)$/);
    await retry.click();
    await selected(/^(Film studio|Film)$/);
    await stalled.abort();
    await page.goBack();
    await selected(/^(Controls|Input)$/);
    await page.locator('[data-search-open]').click();
    await page.locator('.search input').fill('calendar');
    await page.locator('.search [role=option]').first().waitFor();
    await page.keyboard.press('Escape');
    await selected(/^(Controls|Input)$/);

    // Guides have no part switcher. Only offer the shelves that can open there.
    await page.goto('https://example.test/docs/glance/');
    const demo = page.locator('[data-demo][data-route=glance]').first();
    await demo.locator('[data-demo-toggle]').click();
    const local = demo.getByRole('tablist', { name: 'Glance cards' });
    await local.getByRole('tab', { name: 'Travel' }).waitFor({ state: 'attached' });
    assert.equal(await local.getByRole('tab', { name: 'Music' }).count(), 0);
    assert.deepEqual(errors, []);
} finally {
    await browser.close();
}
