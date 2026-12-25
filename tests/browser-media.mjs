// The media page of the gallery in a real browser: a film plays, a chosen and a dropped file open,
// a document is searched, and a file is saved and stopped. Used by browser-engines.mjs.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';

const film = readFileSync('examples/media_player/lagoon.webm');
const document = readFileSync('examples/pdf_view/lagoon.pdf');

// `picture(name)` may keep a picture of the page at a point of the run.
export async function checkMedia(page, address, picture = async () => {}) {
    await page.setViewportSize({width: 1200, height: 1100});
    await page.goto(address);
    await page.waitForSelector('#gallery[data-ready="true"]');
    const node = (name, role) => page.locator(`.rg-tree ${role ? `[role=${role}]` : ''}[aria-label=${JSON.stringify(name)}]`).first();
    const says = text => page.waitForFunction(text =>
        [...document.querySelectorAll('.rg-tree *')].some(e => (e.getAttribute('aria-label') ?? '').includes(text)), text);
    async function click(name, role) {
        const box = await node(name, role).boundingBox();
        assert(box, 'Missing ' + name);
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
        return box;
    }
    // The sum of the colors under a box, to see that something moves.
    const look = box => page.evaluate(({x, y, width, height}) => {
        const canvas = document.querySelector('canvas'), at = canvas.getBoundingClientRect(), k = canvas.width / at.width;
        const data = canvas.getContext('2d').getImageData((x - at.x) * k, (y - at.y) * k, width * k, height * k).data;
        let sum = 0;
        for (let i = 0; i < data.length; i += 4) sum = (sum * 31 + data[i] + 256 * data[i + 1]) % 1e12;
        return sum;
    }, box);

    // The document, read in Rust.
    await says('Page 1 of 6');
    await picture('opened');

    // The film.
    await node('Play').waitFor({state: 'attached'});
    await page.waitForFunction(() => {
        const slider = [...document.querySelectorAll('.rg-tree [role=slider]')].find(e => /Time|Position/.test(e.getAttribute('aria-label')));
        return Number(slider?.getAttribute('aria-valuemax')) > 11;
    });
    const button = await click('Play', 'button');
    const sky = {x: button.x, y: button.y - 260, width: 300, height: 200};
    await node('Pause').waitFor({state: 'attached'});
    const seen = new Set();
    for (let n = 0; n < 40 && seen.size < 4; n++) {
        seen.add(await look(sky));
        await page.waitForTimeout(50);
    }
    assert(seen.size >= 4, 'the picture of the film stands still');
    await picture('playing');
    await click('Pause', 'button');
    await node('Play').waitFor({state: 'attached'});

    // A chosen file, and what is saved is what was chosen.
    const zone = 'Film, sound or PDF';
    async function choose(name, mimeType, buffer) {
        const dialog = page.waitForEvent('filechooser');
        await click(zone);
        await (await dialog).setFiles({name, mimeType, buffer});
        await says(name);
    }
    await choose('guide.pdf', 'application/pdf', document);
    await says('Page 1 of 6');
    const download = page.waitForEvent('download');
    await click('Save a copy', 'button');
    const saved = await download;
    assert.equal(saved.suggestedFilename(), 'guide.pdf');
    assert.deepEqual(readFileSync(await saved.path()), document);
    await says('Saved in your downloads');

    // A search in the document.
    await click('Search', 'button');
    await page.keyboard.type('high tide');
    await says('1 of 2');
    await says('Page 3 of 6');
    await picture('search');

    // A dropped file.
    const target = await node(zone).boundingBox();
    await page.evaluate(({x, y, bytes}) => {
        const data = new DataTransfer();
        data.items.add(new File([Uint8Array.from(bytes)], 'dropped.webm', {type: 'video/webm'}));
        for (const kind of ['dragenter', 'dragover', 'drop'])
            document.querySelector('canvas').dispatchEvent(new DragEvent(kind,
                {bubbles: true, cancelable: true, clientX: x, clientY: y, dataTransfer: data}));
    }, {x: target.x + 20, y: target.y + 20, bytes: [...film]});
    await says('dropped.webm');
    await node('Play').waitFor({state: 'attached'});

    // A large file is stopped on its way and leaves nothing.
    await choose('large.bin', 'application/octet-stream', Buffer.alloc(45 << 20, 7));
    let came = false;
    page.once('download', () => { came = true; });
    await click('Save a copy', 'button');
    await click('Cancel', 'button');
    await says('Stopped');
    const shelf = () => page.evaluate(async () => {
        const all = [];
        try {
            const root = await navigator.storage.getDirectory();
            for await (const folder of root.values()) for await (const name of folder.keys()) all.push(name);
        } catch { /* no private storage here */ }
        return all;
    });
    // The browser needs a moment to take its parts away, on a busy machine a longer one.
    await page.waitForTimeout(300);
    let left = await shelf();
    for (const end = Date.now() + 10_000; left.length && Date.now() < end; left = await shelf()) await page.waitForTimeout(100);
    assert(!came, 'a stopped file was saved');
    assert.deepEqual(left, [], 'parts of a stopped file stay');
}
