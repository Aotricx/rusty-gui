// PLAYWRIGHT_CORE=… node tests/finder-browser.mjs <built site> [engine] [pictures]
import { createRequire } from 'node:module';
import { resolve, join } from 'node:path';
import { readFileSync, writeFileSync } from 'node:fs';
import assert from 'node:assert/strict';

const driver = createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE || 'playwright-core');
const [, , root, engine, pictures] = process.argv;
const site = resolve(root);
const base = 'https://example.test/library/';
const mime = {html:'text/html', js:'text/javascript', mjs:'text/javascript', css:'text/css',
    wasm:'application/wasm', webp:'image/webp', svg:'image/svg+xml'};

async function run(name) {
    const browser = await driver[name].launch();
    try {
        const errors = [];
        for (const [width, colorScheme] of [[320,'light'],[360,'light'],[390,'dark'],[1280,'light'],[1920,'dark']]) {
            const page = await browser.newPage({viewport:{width,height:800}, colorScheme,
                hasTouch:width < 500, reducedMotion: width === 390 ? 'reduce' : 'no-preference'});
            await page.addInitScript(() => Object.defineProperty(navigator, 'clipboard', {
                value: {writeText: async text => { window.copied = text; }}
            }));
            page.on('pageerror', error => errors.push(String(error)));
            page.on('console', message => { if (message.type() === 'error') errors.push(message.text()); });
            const loads = new Map();
            let release;
            const held = new Promise(resolve => { release = resolve; });
            await page.route('**/*', async route => {
                const url = route.request().url();
                const path = url.split('?')[0].slice(base.length);
                if (!url.startsWith(base)) return route.abort();
                const file = join(site, path.endsWith('/') ? path+'index.html' : path);
                try {
                    const body = readFileSync(file);
                    if (path.endsWith('.webp')) await held;
                    loads.set(path, body.length);
                    await route.fulfill({body,contentType:mime[file.split('.').pop()] || 'application/octet-stream'});
                } catch (error) {
                    errors.push(String(error));
                    await route.abort();
                }
            });
            const bytes = () => [...loads.values()].reduce((a,b) => a+b,0);
            const fits = async () => {
                const bad = await page.evaluate(() => {
                    const small = [...document.querySelectorAll('.finder :is(button,a,label,select,input[type=search])')]
                        .filter(node => node.offsetHeight && (node.offsetHeight < 44 || node.offsetWidth < 44));
                    return [document.documentElement.scrollWidth - innerWidth, ...small.map(n => n.outerHTML)];
                });
                assert.deepEqual(bad,[0]);
            };
            const shot = async label => {
                await fits();
                await page.waitForFunction(() => [...document.querySelectorAll('[data-shot]')].every(img => {
                    const box = img.parentElement.getBoundingClientRect();
                    return box.top >= innerHeight || box.bottom < 0 || img.classList.contains('ready') && img.naturalWidth > 0;
                }));
                if (pictures && name === 'chromium') await page.screenshot({path:join(pictures,label+width+'.png')});
            };
            await page.goto(base+'all-widgets/', {waitUntil:'domcontentloaded'});
            await page.waitForFunction(() => document.querySelector('.tiles img').hasAttribute('src'));
            assert.ok(await page.evaluate(() => [...document.querySelectorAll('.tiles img')].every(img => {
                const {top} = img.parentElement.getBoundingClientRect();
                if (top >= innerHeight * 2) return true;
                if (top >= innerHeight) return img.hasAttribute('src');
                return img.getAttribute('fetchpriority') === 'high' &&
                    getComputedStyle(img.parentElement, '::before').content !== 'none';
            })), 'prioritize the visible outlines and request one screen ahead');
            if (pictures && name === 'chromium' && width === 390) {
                // A normal screenshot waits for document.fonts.ready, which
                // waits for the very resources we deliberately hold here.
                const session = await page.context().newCDPSession(page);
                const {data} = await session.send('Page.captureScreenshot');
                writeFileSync(join(pictures,'loading390.png'), Buffer.from(data,'base64'));
                await session.detach();
            }
            release();
            await page.waitForFunction(() => document.querySelector('.tiles img').naturalWidth > 0);
            assert.ok(![...loads.keys()].some(key => key.endsWith('.wasm')));
            await shot('browse');
            assert.equal(await page.locator('[data-item=HeartRate] strong').innerText(), 'Heart rate');
            const initial = bytes();
            if (width >= 360 && width < 500) {
                const cards = await page.locator('.tiles a').evaluateAll(links =>
                    links.slice(0,6).map(link => link.getBoundingClientRect().top));
                assert.equal(cards[0], cards[1]);
                assert.ok(await page.locator('[data-item=Table] img').evaluate(img =>
                    img.getBoundingClientRect().width > img.parentElement.clientWidth * 1.4),
                    'show the table heading and first row at a readable scale');
                assert.ok(cards[5] < 800, 'at least three rows start on screen');
            }
            assert.ok(await page.locator('[data-item=HeartRate] img').evaluate(img =>
                img.getBoundingClientRect().width >= img.parentElement.clientWidth * 0.99),
                'fill the picture width with the heart rate');
            assert.ok(await page.locator('[data-item=PickList] img').evaluate(img => {
                const width = Number(img.parentElement.dataset.frame.split(' ')[2]);
                return img.getBoundingClientRect().width * width / 320 > img.parentElement.clientWidth * 0.8;
            }), 'the dropdown uses most of its card');
            await page.emulateMedia({colorScheme:colorScheme === 'dark' ? 'light' : 'dark'});
            await page.waitForFunction(mode => document.querySelector('.tiles img').src.endsWith(mode+'.webp'),
                colorScheme === 'dark' ? 'light' : 'dark');
            await page.emulateMedia({colorScheme});
            await page.waitForFunction(mode => document.querySelector('.tiles img').src.endsWith(mode+'.webp'), colorScheme);
            assert.ok([...loads.keys()].filter(key => key.endsWith('.webp')).length <
                await page.locator('.tiles img').count(), 'defer offscreen images');
            if (width === 1280) {
                await page.hover('[data-item=HeartRate]');
                await page.waitForSelector('.tiles canvas');
                await shot('hover');
                assert.ok(await page.locator('[data-item=HeartRate]').evaluate(link => {
                    const img = link.querySelector('[data-shot]');
                    const canvas = link.querySelector('canvas');
                    return Math.abs(canvas.clientHeight / canvas.clientWidth -
                        img.naturalHeight / img.naturalWidth) < 0.01;
                }), 'the live tile keeps the entire thumbnail in view');
                await page.hover('#find');
                await page.waitForSelector('.tiles canvas',{state:'detached'});
            }
            for (const [topic,item] of [['Money','BudgetCard'],['Health','HeartRate'],['Lists and tables','Table']]) {
                const button = page.getByRole('button',{name:topic,exact:true});
                await button.click();
                assert.equal(await button.getAttribute('aria-pressed'),'true');
                await page.waitForSelector('[data-item='+item+']');
                assert.equal(await page.locator('[data-item=Thermostat]').count(),0);
            }
            await page.click('#reset');
            await page.evaluate(() => scrollTo(0, 3000));
            await page.click('#refine');
            await page.selectOption('#kind','Glance · Body');
            await page.check('#moving');
            await page.check('#data');
            await page.waitForSelector('[data-item=HeartRate]');
            assert.equal(await page.locator('[data-item=Thermostat]').count(), 0);
            await page.click('#reset');
            await page.check('#touch');
            await page.click('#size label:has(input[value="medium"])');
            await page.fill('#find','thermosat');
            await page.waitForSelector('[data-item=Thermostat]');
            await shot('filtered');
            await page.click('#reset');
            await page.fill('#find','bpm');
            await page.press('#find','Enter');
            await page.waitForURL('**/heartrate/');
            await page.getByText('Running',{exact:true}).waitFor();
            await page.waitForSelector('canvas');
            await shot('live');
            console.log(name, width, {initial, throughDetail:bytes(), wasm:loads.get('assets/rt/finder.wasm')});
            await page.click('#state label:has(input[value="offline"])');
            await page.click('#scale label:has(input[value="small"])');
            await page.getByText('Running',{exact:true}).waitFor();
            assert.equal(await page.locator('#scale :checked').inputValue(),'small');
            assert.equal(await page.locator('#state :checked').inputValue(),'offline');
            await shot('small');
            await page.click('#pause');
            assert.equal(await page.locator('canvas').count(),0);
            await page.click('#restart');
            await page.getByText('Running',{exact:true}).waitFor();
            await page.click('.copy');
            assert.match(await page.evaluate(() => window.copied), /HeartRate::new/);
            await shot('code');
            await page.goBack();
            await page.waitForSelector('#find');
            assert.equal(await page.inputValue('#find'),'bpm');
            await page.fill('#find','a table that sorts');
            await page.click('[data-item=Table]');
            await page.getByText('Running',{exact:true}).waitFor();
            await page.locator('canvas').first().focus();
            await page.keyboard.press('Tab');
            await shot('table');
            if (width === 320) {
                await page.goto(base+'all-widgets/picklist/');
                await page.click('#state label:has(input[value="disabled"])');
                await page.getByText('Running',{exact:true}).waitFor();
                await shot('disabled');
                await page.addInitScript(() => { window.WebAssembly = undefined; });
                loads.clear();
                await page.goto(base+'all-widgets/thermostat/');
                await page.waitForSelector('article pre');
                await shot('static');
                assert.ok(![...loads.keys()].some(key => key.endsWith('.wasm')));
            }
            await page.close();
        }
        assert.deepEqual(errors,[]);
    } finally { await browser.close(); }
}
await Promise.all((engine ? [engine] : ['webkit','chromium']).map(run));
