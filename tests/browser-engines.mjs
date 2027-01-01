// Optional CI browser driver. Fulfill requests for the actual release files
// in memory, preserving relative URLs and MIME types without a local server.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { checkHold, holdPage } from './browser-hold.mjs';
import { checkMedia } from './browser-media.mjs';
import { checkShadow } from './browser-shadow.mjs';

const driver = createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE || 'playwright-core');
const [, , directory, ...engines] = process.argv;
const dir = resolve(directory || '.private/www');
const base = 'https://gallery.example.test/components/';
const assets = new Map();
for (const [contentType, files] of [
    ['text/html', ['index.html', 'site.html']],
    ['text/css', ['site.css', 'gallery.css']],
    ['text/javascript', ['gallery.mjs', 'host.mjs', 'scene.mjs', 'scene3d.mjs', 'access.mjs', 'files.mjs', 'media.mjs']],
    ['application/wasm', ['portable.wasm']],
]) {
    for (const file of files) {
        assets.set(base + file, {contentType, body: readFileSync(join(dir, file))});
    }
}
assets.set(base + 'hold.html', {contentType: 'text/html', body: holdPage});
const fixture = readFileSync('tests/browser.html', 'utf8')
    .replace('SITE_BASE64', assets.get(base + 'site.html').body.toString('base64'));

// Serve the application page with the shipped policy, so a violation fails the run.
const policy = readFileSync('web/_headers', 'utf8').match(/Content-Security-Policy: (.+)/)[1].trim();

function respond(route) {
    const url = new URL(route.request().url());
    const adaptive = url.searchParams.has('adaptive');
    url.search = '';
    if (url.href === base + 'fixture.html') {
        return route.fulfill({
            contentType: 'text/html',
            body: fixture.replace('data-adaptive="false"', 'data-adaptive="' + adaptive + '"'),
        });
    }
    const asset = assets.get(url.href);
    if (!asset) return route.abort();
    const headers = url.href === base + 'index.html' ? {'content-security-policy': policy} : {};
    return route.fulfill({...asset, headers});
}

async function checkLinks(page) {
    await page.setViewportSize({width: 390, height: 844});
    async function selected(label) {
        await page.waitForSelector('#gallery[data-ready="true"]');
        const tab = page.locator('.rg-tree [role=tab][aria-selected=true]').first();
        assert.equal(await tab.getAttribute('aria-label'), label, page.url());
    }
    await page.goto(base + 'site.html');
    const menu = page.locator('select[name=section]');
    assert.equal(await menu.inputValue(), 'controls');
    // Phone tabs use the same full names as the site's section picker.
    const sections = await menu.locator('option').evaluateAll(options => options.map(o => [o.value, o.label]));
    assert.equal(new Set(sections.map(([id]) => id)).size, sections.length);
    await menu.selectOption('browser');
    await page.getByRole('button', {name: /Open gallery/}).click();
    await page.waitForURL(base + 'index.html?section=browser');
    await selected('Browser');
    const tabs = page.locator('.rg-tree [role=tablist][aria-label="Gallery sections"] [role=tab]');
    const labels = await tabs.evaluateAll(nodes => nodes.map(tab => tab.getAttribute('aria-label')));
    assert.deepEqual(labels.sort(), sections.map(([, label]) => label).sort());
    // Exercise the entry module independently of the host fixture, including
    // unknown and oversized URL parameters that should use the default page.
    for (const [id, label] of sections) {
        await page.goto(base + 'index.html?section=' + id);
        await selected(label);
    }
    for (const id of ['unknown', 'a'.repeat(1025)]) {
        await page.goto(base + 'index.html?section=' + id);
        await selected('Controls');
    }
}

async function run(name) {
    const options = name === 'chromium' && process.env.CHROME ? {executablePath: process.env.CHROME} : {};
    const browser = await driver[name].launch(options);
    try {
        const page = await browser.newPage({viewport: {width: 1280, height: 960}});
        const errors = [];
        page.on('pageerror', error => {
            console.error(name, error.message);
            errors.push(error.message);
        });
        page.on('console', message => {
            if (message.type() === 'error') console.error(name, message.text().slice(0, 256));
        });
        await page.exposeFunction('rgViolation', text => errors.push(text));
        await page.addInitScript(() => addEventListener('securitypolicyviolation',
            event => globalThis.rgViolation(event.violatedDirective + ' ' + event.blockedURI)));
        // Chosen files play from blob: addresses, which WebKit shows to the driver as well.
        await page.route(url => url.protocol !== 'blob:', respond);
        for (const adaptive of [false, true]) {
            await page.emulateMedia({
                reducedMotion: adaptive ? 'reduce' : 'no-preference',
                forcedColors: adaptive ? 'active' : 'none',
            });
            await page.goto(base + 'fixture.html' + (adaptive ? '?adaptive' : ''));
            await page.waitForFunction(() => ['PASS', 'FAIL'].includes(document.title));
            const result = await page.locator('output').textContent();
            console.log(name, browser.version(), adaptive ? 'adaptive' : 'ordinary', result);
            assert.match(result, /^PASS browser gallery/);
        }
        await checkLinks(page);
        // RG_SHOTS names a folder for pictures of the run.
        const picture = async step => {
            if (!process.env.RG_SHOTS) return;
            // For a picture the driver adds a style of its own, which the policy refuses.
            const before = errors.length;
            await page.screenshot({path: join(process.env.RG_SHOTS, name + '-' + step + '.png')});
            errors.length = before;
        };
        await checkHold(browser, name, respond, base + 'hold.html');
        await checkShadow(page);
        await checkMedia(page, base + 'index.html?section=media', picture);
        assert.deepEqual(errors, []);
        console.log(name, 'passed the website form and all gallery deep links');
    } finally {
        await browser.close();
    }
}

const runs = await Promise.allSettled((engines.length ? engines : ['firefox', 'webkit']).map(run));
for (const result of runs) {
    if (result.status === 'rejected') {
        console.error(result.reason);
        process.exitCode = 1;
    }
}
