// What each widget costs in a browser on a phone.
//
//   PLAYWRIGHT_CORE=… node tests/browser-speed.mjs <folder> [chromium|webkit]… [--only name,name] [--json file] [--same | --pages | --counts]
//
// The folder holds one_widget.wasm, host.mjs and scene.mjs, which scripts/speed.sh puts there. The
// script drives the clock, so sixty pictures of a second take as long as the work in them and a run
// is over in about a minute. Chromium runs with the processor slowed four times. WebKit has no such
// brake; its times are multiplied by four, which the table says.
//
// The time is that of the main thread: the widget, its commands, and handing them to the canvas.
// The pixels are drawn by the graphics chip, which a machine without a display does not have. Their
// number stands in the table instead.
//
// With --same it measures nothing. It opens each widget twice, once painted whole and once only where
// it changed, does the same with both and compares the pixels.
//
// With --pages it opens every section of the gallery as a guide of the docs site does on a phone. That
// needs portable.wasm in the folder. The first picture is then without the time of the network.
import { readFileSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';

const driver = createRequire(import.meta.url)(process.env.PLAYWRIGHT_CORE || 'playwright-core');
const args = process.argv.slice(2);
const option = name => {
    const at = args.indexOf(name);
    return at < 0 ? '' : args.splice(at, 2)[1];
};
const flag = name => args.includes(name) && !!args.splice(args.indexOf(name), 1);
const only = option('--only').split(',').filter(Boolean), json = option('--json'), same = flag('--same'), pages = flag('--pages');
// Limits on one moving picture, including first uploads of textures. Count at full
// resolution with a driven clock so the speed of the build machine cannot decide a pass.
const counts = flag('--counts');
const budgets = {
    // widget: [commands, KiB]
    sleep: [95, 24],
    track: [400, 50],
    'heart-rate': [100, 30],
    contrast: [20, 560],
    'companion-states': [25, 65],
    'companion-species': [20, 55],
    'tear-ticket': [40, 120],
    'photo-crop': [70, 50],
    'orb-states': [155, 200],
    'orb-styles': [40, 235],
    'pottery-wheel': [45, 540],
    'pottery-clay': [45, 840],
};
if (counts && (same || pages || only.some(name => !Object.hasOwn(budgets, name)))) {
    throw Error('--counts needs a widget with a budget and cannot be combined with --same or --pages');
}
const [directory, ...engines] = args;
const dir = resolve(directory);
const base = 'https://speed.example.test/';
// How far a patch may be off, of 255. Chromium leaves out the palest row of pixels of a letter that ends
// on the edge of a part, which is a third of a point. WebKit without a screen leaves stains now and then,
// whole or in parts, so it cannot be compared.
const SEEN = 30;
const types = { html: 'text/html', mjs: 'text/javascript', wasm: 'application/wasm' };

/// Runs in the page. It has the calls of the host, a clock of its own and nothing that waits.
async function setup([program, count]) {
    const { renderer, paintings, font, news } = await import('./scene.mjs');
    const module = await WebAssembly.compileStreaming(fetch(program));
    const decoder = new TextDecoder(), encoder = new TextEncoder();
    const [W, H, SCALE] = [390, 760, 3];
    globalThis.open = async (name, { live = true, patches = 1, canvas = document.querySelector('canvas') } = {}) => {
        let api, now = 0, wakes = [], begun = performance.now();
        const string = (p, n) => decoder.decode(new Uint8Array(api.memory.buffer, p, n));
        const pen = document.createElement('canvas').getContext('2d');
        const pictures = paintings(bytes => decoder.decode(bytes));
        const env = {
            rg_wake_after: delay => { wakes.push(now + delay); },
            rg_measure: (p, n, size, face) => { pen.font = font(size, face); return pen.measureText(string(p, n)).width; },
            rg_letter: (letter, face, em, left, above, w, h, out) => {
                pen.font = font(em, face);
                if (out) new Uint8Array(api.memory.buffer, out, w * h).fill(255);
                return pen.measureText(String.fromCodePoint(letter)).width;
            },
            rg_painting_paint: (id, w, h, scale, start, p, n) => pictures.paint(id, w, h, scale, start, api.memory.buffer, p, n, api, null),
            rg_painting_light: (id, part, wide, high, out) => +pictures.light(id, part, wide, high, new Uint8Array(api.memory.buffer, out, wide * high * 4)),
            rg_painting_drop: id => pictures.drop(id),
            rg_request() {}, rg_scene3d: () => 0, rg_media: () => 0,
            rg_epoch_days: () => 20000, rg_epoch_ms: () => 20000 * 864e5 + now,
            rg_saved_read: () => -1, rg_saved_write: () => 0, 
            // The time in a frame is real, so that the host notices what it cannot keep up with.
            rg_now_ms: () => now + (live ? performance.now() - begun : 0),
        };
        // A module may ask for calls that this page does not know. They do nothing.
        const imports = { env: new Proxy(env, { get: (o, k) => o[k] ?? (() => 0), has: () => true }) };
        const started = performance.now();
        api = (await WebAssembly.instantiate(module, imports)).exports;
        const write = (text, to) => {
            const bytes = encoder.encode(text);
            const place = to(bytes.length);
            new Uint8Array(api.memory.buffer, place, bytes.length).set(bytes);
        };
        write(name, api.rg_route);
        canvas.width = W * SCALE; canvas.height = H * SCALE;
        const paint = renderer(canvas.getContext('2d', { alpha: false, willReadFrequently: !live }), bytes => decoder.decode(bytes),
            { get: pictures.get, film: () => null });
        api.rg_canvas_drawings?.();
        api.rg_init(0, 0);
        api.rg_patches?.(patches);
        let flags = api.rg_resize(W, H, SCALE, 1);
        const seen = { pictures: 0, bytes: 0, commands: 0, pixels: 0, module: 0, canvas: 0 };
        const uploaded = new Set();
        begun = started;
        const draw = () => {
            flags = api.rg_frame();
            const made = performance.now();
            seen.module += made - begun;
            if (!(flags & 2)) return false;
            const at = api.rg_data(), size = api.rg_size();
            const parts = news?.(api) ?? null;
            if (parts?.length !== 0) paint(api.memory.buffer, at, size, SCALE, api, null, false, parts);
            seen.canvas += performance.now() - made;
            const view = new DataView(api.memory.buffer, at, size);
            for (let i = 4; i < size; i += view.getUint32(i + 4, true)) {
                seen.commands++;
                if (count && [6, 10].includes(view.getUint32(i, true))) {
                    const id = view.getFloat32(i + 84, true);
                    if (id && !uploaded.has(id)) {
                        uploaded.add(id);
                        seen.bytes += api.rg_texture_size(id);
                    }
                }
            }
            seen.pictures++;
            seen.bytes += size;
            const all = W * H;
            seen.pixels += parts ? parts.reduce((n, r) => n + r[2] * r[3], 0) / all : 1;
            return true;
        };
        draw();
        const first = performance.now() - started;
        const nodes = () => JSON.parse(string(api.rg_access(), api.rg_access_size()));
        const event = (kind, x = 0, y = 0, a = 0) => {
            const at = performance.now();
            if (kind && kind !== 28) begun = at;
            flags = api.rg_event(kind, x, y, a, 0, 0);
            // `step` measures its own.
            if (kind && kind !== 28) seen.module += performance.now() - at;
        };
        const step = ms => {
            begun = performance.now();
            now += ms;
            if (wakes.some(at => at <= now)) { wakes = wakes.filter(at => at > now); event(28); }
            if (flags & 4) event(0, 0, 0, ms);
            return draw();
        };
        return { first, seen, nodes, event, step, api, names: () => nodes()[0].label };
    };
    // One widget: its first picture, what a finger makes of it, and whether it comes to rest.
    globalThis.measure = async name => {
        const one = await globalThis.open(name, { live: !count });
        const { seen, event, step, nodes } = one;
        const result = { name, first: one.first, bytes: seen.bytes, commands: seen.commands };
        // The browser draws what the canvas has got when the script lets it.
        const picture = () => new Promise(requestAnimationFrame);
        const zero = () => Object.keys(seen).forEach(k => { seen[k] = 0; });
        for (let i = 0; i < 90; i++) step(16.7);
        await picture();
        zero();
        // Does something move while nobody does anything?
        for (let i = 0; i < 60; i++) step(16.7);
        await picture();
        result.rest = seen.pictures;
        const inView = nodes().filter(n => n.interactive && !n.disabled && n.y >= 0 && n.y + n.h <= 760 && n.w * n.h > 0);
        const start = inView.filter(n => /^(Play|Start|Run|Brew|Record|Demo|Replay)/.test(n.label));
        const largest = [...inView].sort((a, b) => b.w * b.h - a.w * a.h);
        const touch = [...new Set([...start, ...largest])].slice(0, 3);
        const times = [];
        const timed = work => {
            const { pictures, module, canvas } = seen;
            work();
            const more = seen.pictures - pictures;
            if (more) times.push((seen.module + seen.canvas - module - canvas) / more);
        };
        zero();
        // What moves by itself, with nothing to touch.
        if (!touch.length && result.rest) for (let i = 0; i < 60; i++) timed(() => step(16.7));
        for (const n of touch) {
            const [x, y] = [n.x + n.w / 2, n.y + n.h / 2];
            timed(() => { event(2, x, y); step(16.7); });
            // A finger that pulls, and what follows when it lets go.
            for (let i = 1; i <= 12; i++) timed(() => { event(1, x + i * Math.min(6, n.w / 30), y); step(16.7); });
            timed(() => { event(3, x + 12 * Math.min(6, n.w / 30), y); step(16.7); });
            for (let i = 0; i < 12; i++) timed(() => step(16.7));
            await picture();
            timed(() => { event(2, x, y); step(16.7); event(3, x, y); step(16.7); });
            for (let i = 0; i < 12; i++) timed(() => step(16.7));
            await picture();
        }
        times.sort((a, b) => a - b);
        const n = times.length || 1, pictures = seen.pictures || 1;
        Object.assign(result, {
            moved: times.length, module: seen.module / pictures, canvas: seen.canvas / pictures, mid: times[n >> 1] ?? 0, slow: times[Math.floor(n * 0.95)] ?? 0,
            moving: seen.bytes / pictures, drawn: seen.commands / pictures,
            pixels: seen.pixels / pictures, memory: one.api.memory.buffer.byteLength,
        });
        one.api.rg_destroy();
        return result;
    };
    // The largest difference of a color between a picture painted whole and one painted in parts.
    globalThis.compare = async name => {
        const sheets = [0, 1].map(() => document.createElement('canvas'));
        const both = await Promise.all(sheets.map((canvas, patches) => globalThis.open(name, { live: false, patches, canvas })));
        const all = work => both.forEach(work);
        let worst = 0, where = '';
        const look = at => {
            const [whole, parts] = sheets.map(c => c.getContext('2d').getImageData(0, 0, c.width, c.height).data);
            // Single pixels on an edge are smoothed in another way. A patch of them is a mistake.
            const [wide, high, side] = [W * SCALE, H * SCALE, 6];
            for (let y = 0; y < high; y += side) for (let x = 0; x < wide; x += side) {
                let off = 0;
                for (let dy = 0; dy < side; dy++) for (let i = ((y + dy) * wide + x) * 4, end = i + side * 4; i < end; i++) off += Math.abs(whole[i] - parts[i]);
                off /= side * side * 3;
                if (off > worst) { worst = off; where = `${at} at ${x / SCALE},${y / SCALE}`; }
            }
        };
        const touch = both[0].nodes().filter(n => n.interactive && !n.disabled && n.y >= 0 && n.y + n.h <= H && n.w * n.h > 0)
            .sort((a, b) => b.w * b.h - a.w * a.h).slice(0, 3);
        for (let i = 0; i < 20; i++) all(o => o.step(33));
        look('rest');
        for (const [t, n] of touch.entries()) {
            const [x, y] = [n.x + n.w / 2, n.y + n.h / 2];
            all(o => { o.event(2, x, y); o.step(16); });
            for (let i = 1; i <= 6; i++) all(o => { o.event(1, x + i * 5, y); o.step(16); });
            look(`pull ${t}`);
            all(o => { o.event(3, x + 30, y); o.step(16); o.event(2, x, y); o.step(16); o.event(3, x, y); });
            for (let i = 0; i < 8; i++) all(o => o.step(40));
            look(`press ${t}`);
        }
        const share = both[1].seen.pixels / Math.max(1, both[1].seen.pictures);
        all(o => o.api.rg_destroy());
        return { worst, where, share };
    };
}

/// The routes of the gallery, and those of the shelves of its cards.
function sections() {
    const read = name => readFileSync(new URL(`../examples/gallery/${name}.rs`, import.meta.url), 'utf8');
    const names = [...read('sections').matchAll(/^    \("([a-z]+)",/gm)].map(m => m[1]);
    return names.map(name => `fit/${name}`);
}

async function run(name) {
    // The newer way without a window has the graphics chip.
    const browser = await driver[name].launch(name !== 'chromium' ? {}
        : process.env.CHROME ? { executablePath: process.env.CHROME } : { channel: 'chromium', args: ['--enable-gpu'] });
    const slowed = name === 'chromium', results = [];
    async function open() {
        const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
        page.on('pageerror', error => console.error(name, error.message));
        await page.route('**', route => {
            const file = new URL(route.request().url()).pathname.slice(1);
            if (file === 'index.html') return route.fulfill({ contentType: types.html, body: '<!doctype html><canvas></canvas>' });
            try {
                return route.fulfill({ contentType: types[file.split('.').pop()], body: readFileSync(join(dir, file)) });
            } catch { return route.abort(); }
        });
        await page.goto(base + 'index.html');
        await page.evaluate(setup, [pages ? './portable.wasm' : './one_widget.wasm', counts]);
        if (slowed && !counts) await (await page.context().newCDPSession(page)).send('Emulation.setCPUThrottlingRate', { rate: 4 });
        return page;
    }
    let compiled = 0;
    try {
        const tabs = await Promise.all(Array.from({ length: 4 }, open));
        const all = only.length ? [...only] : counts ? Object.keys(budgets) : pages ? sections()
            : (await tabs[0].evaluate(async () => (await globalThis.open('')).names())).split(' ');
        if (pages) compiled = await tabs[0].evaluate(async () => {
            const bytes = await (await fetch('./portable.wasm')).arrayBuffer(), started = performance.now();
            await WebAssembly.compile(bytes);
            return performance.now() - started;
        });
        await Promise.all(tabs.map(async page => {
            for (let widget; (widget = all.shift());) {
                try {
                    if (same) {
                        const { worst, where, share } = await page.evaluate(n => globalThis.compare(n), widget);
                        results.push(share);
                        if (worst > SEEN) { console.error(`${name} ${widget}: painted in parts it differs by ${worst.toFixed(1)} (${where})`); process.exitCode = 1; }
                        continue;
                    }
                    const r = await page.evaluate(n => globalThis.measure(n), widget);
                    if (counts) {
                        const [commands, kb] = budgets[widget];
                        console.log(name, widget, Math.ceil(r.drawn), 'commands,', Math.ceil(r.moving / 1024), 'KiB');
                        if (!r.moved || r.drawn > commands || r.moving > kb * 1024) {
                            console.error(widget, 'expected motion within', commands, 'commands and', kb, 'KiB');
                            process.exitCode = 1;
                        }
                        continue;
                    }
                    if (!slowed) for (const k of ['first', 'module', 'canvas', 'mid', 'slow']) r[k] *= 4;
                    results.push(r);
                } catch (error) { console.error(name, widget, error.message.split('\n')[0]); process.exitCode = 1; }
            }
        }));
        if (pages) console.log(`${name}: the program compiles in ${(slowed ? compiled : compiled * 4).toFixed(0)} ms`);
        return [name, results];
    } finally { await browser.close(); }
}

// One after the other, since they would slow each other down.
const all = {};
for (const name of same ? ['chromium'] : engines.length ? engines : ['chromium', 'webkit']) all[name] = (await run(name))[1];
if (json) writeFileSync(json, JSON.stringify(all));
for (const [name, results] of Object.entries(counts ? {} : all)) {
    if (same) {
        console.log(`${name}: ${results.length} widgets compared, painted in parts ${(100 * results.reduce((n, r) => n + r, 0) / results.length).toFixed(0)} % of the area`);
        continue;
    }
    const whole = r => r.module + r.canvas;
    results.sort((a, b) => whole(b) - whole(a));
    const sum = k => results.reduce((n, r) => n + r[k], 0);
    console.log(`\n${name}, processor slowed four times${name === 'chromium' ? '' : ' (times multiplied)'}: ${results.length} widgets`);
    console.log('widget                    first ms  a frame:  widget  canvas  95 % ms   commands   KB/picture  area %  rest/s  memory MB');
    for (const r of results) console.log(r.name.padEnd(26) + [
        [r.first.toFixed(1), 8], [whole(r).toFixed(1), 9], [r.module.toFixed(1), 9], [r.canvas.toFixed(1), 8], [r.slow.toFixed(1), 9], [r.drawn.toFixed(0), 11],
        [(r.moving / 1024).toFixed(1), 13], [(r.pixels * 100).toFixed(0), 8], [r.rest.toFixed(1), 8], [(r.memory / 1048576).toFixed(1), 11],
    ].map(([v, n]) => v.padStart(n)).join(''));
    console.log(`over 16 ms: ${results.filter(r => whole(r) > 16).length}, drawing at rest: ${results.filter(r => r.rest > 0).length}, median ${results.map(whole).sort((a, b) => a - b)[results.length >> 1]?.toFixed(1)} ms, commands in all ${sum('drawn').toFixed(0)}`);
}
