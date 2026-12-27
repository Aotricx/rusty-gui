// A page that scrolls holds still while a finger pulls a lever of the application in it.
import assert from 'node:assert/strict';

/** The page of an embedder: an application higher than the window, which the page scrolls past. */
export const holdPage = `<!doctype html><meta name="viewport" content="width=device-width">
<link rel="stylesheet" href="gallery.css"><style>
html,body{height:auto;overflow:visible}#app{height:2400px}
#app,#app *{touch-action:pan-y pinch-zoom!important;overscroll-behavior:auto!important}</style><div id="app"></div><script type="module">
import {mount} from './host.mjs';
await mount(document.getElementById('app'),new URL('./portable.wasm',import.meta.url),{route:'inline/fields'});
document.title='ready';</script>`;

export async function checkHold(browser, name, respond, address) {
    const context = await browser.newContext({viewport: {width: 390, height: 844}, hasTouch: true,
        ...(name === 'firefox' ? {} : {isMobile: true})});
    try {
        const page = await context.newPage();
        const errors = [];
        page.on('pageerror', error => errors.push(error.message));
        await page.route(url => url.protocol !== 'blob:', respond);
        await page.goto(address);
        await page.waitForFunction(() => document.title === 'ready');
        const lever = page.locator('.rg-tree [aria-label="Publish the catalog"]').first();
        await lever.waitFor({state: 'attached'});
        const box = async () => lever.evaluate(e => {
            const r = e.getBoundingClientRect();
            return {x: r.x, y: r.y, width: r.width, height: r.height};
        });
        const settle = () => page.evaluate(() => new Promise(done =>
            requestAnimationFrame(() => requestAnimationFrame(() => setTimeout(done, 50)))));
        await page.evaluate(y => scrollTo(0, y), (await box()).y - 300);
        await settle();
        // Whether the page may scroll with a finger that comes down here.
        await page.evaluate(() => {
            globalThis.finger = (kind, x, y) => {
                const canvas = document.querySelector('#app canvas');
                const pointer = {start: 'pointerdown', move: 'pointermove', end: 'pointerup', cancel: 'pointercancel'}[kind];
                const about = {bubbles: true, cancelable: true};
                canvas.dispatchEvent(new PointerEvent(pointer, {...about, pointerId: 77, pointerType: 'touch',
                    isPrimary: true, clientX: x, clientY: y}));
                return canvas.dispatchEvent(new Event('touch' + kind, about));
            };
        });
        const r = await box();
        const held = await page.evaluate(({x, y, width, height}) => {
            const all = [];
            for (let b = y + 4; b < y + height; b += 8) for (let a = x + 4; a < x + width; a += 8) {
                if (!finger('start', a, b)) all.push([a, b]);
                finger('cancel', a, b);
            }
            return all;
        }, r);
        assert.ok(held.length > 4, 'the lever is held');
        assert.ok(held.length < r.width * r.height / 64 / 3, 'only by its grip');
        const mid = n => (Math.min(...held.map(p => p[n])) + Math.max(...held.map(p => p[n]))) / 2;
        const from = [mid(0), mid(1)], center = r.x + r.width / 2, reach = center - from[0];
        // Up over the top and down to the other side.
        const way = Array.from({length: 13}, (_, n) => {
            const turn = Math.PI * n / 12;
            return [center - reach * Math.cos(turn), from[1] - reach * 0.7 * Math.sin(turn)];
        });
        const scrolled = () => page.evaluate(() => scrollY);
        const before = await scrolled();
        if (name === 'chromium') {
            // The only driver that moves a real finger, which would scroll the page.
            const wire = await context.newCDPSession(page);
            const touch = (type, at) => wire.send('Input.dispatchTouchEvent',
                {type, touchPoints: at ? [{x: at[0], y: at[1], id: 1}] : []});
            await touch('touchStart', way[0]);
            for (const at of way.slice(1)) await touch('touchMove', at);
            await touch('touchEnd');
            await settle();
            assert.equal(await scrolled(), before, 'the page holds still');
            assert.equal(await lever.getAttribute('aria-pressed'), 'true', 'the lever is thrown');
            const beside = [r.x + 8, r.y + r.height - 4];
            await touch('touchStart', beside);
            for (let n = 1; n < 12; n++) await touch('touchMove', [beside[0], beside[1] - n * 12]);
            await touch('touchEnd');
            // Beside the grip the page scrolls.
            await page.waitForFunction(y => scrollY > y + 40, before, {timeout: 10000});
        } else {
            const free = await page.evaluate(way => {
                finger('start', ...way[0]);
                const free = way.slice(1).filter(at => finger('move', ...at)).length;
                finger('end', ...way.at(-1));
                return free;
            }, way);
            await settle();
            assert.equal(free, 0, 'no move is left to the page');
            assert.equal(await lever.getAttribute('aria-pressed'), 'true', 'the lever is thrown');
        }
        assert.deepEqual(errors, []);
    } finally {
        await context.close();
    }
}
