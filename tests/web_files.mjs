// The files of a page, without a browser: a small fake of its storage and dialogs.
import assert from 'node:assert/strict';
import test from 'node:test';
import {fileStore, fileRequests} from '../web/files.mjs';

const bytes = (...all) => Uint8Array.from(all);
const text = async blob => new TextDecoder().decode(await blob.arrayBuffer());

// Private storage and its locks, as a browser gives them to every tab of a site.
function storage({fails = false, busy = 0} = {}) {
    const disk = new Map(), held = new Set();
    const handle = name => ({
        async createWritable() {
            if (fails) throw Error('not here');
            return {
                async write({position, data}) {
                    const old = disk.get(name), all = new Uint8Array(Math.max(old.length, position + data.length));
                    all.set(old); all.set(data, position); disk.set(name, all);
                },
                async close() {}, async abort() {},
            };
        },
        async getFile() { return new Blob([disk.get(name)]); },
    });
    const folder = {
        async *keys() { yield* [...disk.keys()]; },
        async removeEntry(name) {
            if (busy-- > 0) throw new DOMException('in use', 'NoModificationAllowedError');
            disk.delete(name);
        },
        async getFileHandle(name) { disk.set(name, bytes()); return handle(name); },
    };
    const locks = {async request(name, options, work) {
        work ??= options;
        if (held.has(name)) return options.ifAvailable ? work(null) : assert.fail('waits for ever');
        held.add(name);
        try { return await work({}); } finally { held.delete(name); }
    }};
    return {disk, held, navigator: {storage: {getDirectory: async () => ({getDirectoryHandle: async () => folder})}, locks}};
}
function page(more = {}) {
    const made = [];
    return {
        made, crypto: globalThis.crypto, setTimeout() {},
        URL: {createObjectURL: blob => { made.at(-1).blob = blob; return 'blob:1'; }},
        document: {createElement(kind) {
            const node = Object.assign(new EventTarget(), {kind, style: {}, clicked: 0, click() { this.clicked++; }, remove() {}});
            made.push(node);
            return node;
        }},
        ...more,
    };
}

test('a chosen file is read in parts, and giving up chooses none', async () => {
    const at = page(), store = fileStore(at);
    const chosen = store.choose({many: false, kinds: '.txt'});
    const field = at.made[0];
    assert.deepEqual([field.clicked, field.multiple, field.accept], [1, false, '.txt'], 'inside the press');
    field.files = [new File(['0123456789'], 'a.txt', {type: 'text/plain'})];
    field.dispatchEvent(new Event('change'));
    const [row] = await chosen;
    assert.deepEqual([row.name, row.size, row.type], ['a.txt', 10, 'text/plain']);
    assert.deepEqual(await store.read(row.file, 8, 5), bytes(56, 57));
    store.forget(row.file);
    await assert.rejects(store.read(row.file, 0, 1), /gone/);
    const none = store.choose();
    at.made[1].dispatchEvent(new Event('cancel'));
    assert.deepEqual(await none, []);
});

// iOS opens its menu where the field is. Without a place it came at the top of the screen, far from
// the thumb.
test('the dialog of a phone opens where the finger was, and leaves nothing in the page', async () => {
    const at = Object.assign(new EventTarget(), page()), shown = new Set();
    at.document.body = {append: node => shown.add(node)};
    const store = fileStore(at);
    at.dispatchEvent(Object.assign(new Event('pointerup'), {clientX: 40, clientY: 700}));
    const chosen = store.pick({kinds: 'image/*', camera: true});
    const [field] = at.made;
    field.remove = () => shown.delete(field);
    assert.ok(shown.has(field) && field.clicked === 1);
    assert.match(field.style.cssText, /left:40px;top:700px/);
    assert.equal(field.capture, 'environment');
    field.files = [new File(['1'], 'a.png')];
    field.dispatchEvent(new Event('change'));
    assert.equal((await chosen)[0].name, 'a.png');
    assert.equal(shown.size, 0);
});

// Chrome lets go of a file a moment after the last write to it was stopped.
test('a stopped file goes although the browser still holds it at first', async () => {
    const {disk, held, navigator} = storage({busy: 3});
    const store = fileStore(page({navigator, setTimeout: globalThis.setTimeout}));
    await store.discard(await store.open('film.mp4', {size: 1 << 30}));
    assert.deepEqual([disk.size, held.size], [0, 0]);
});

test('a small file is collected in memory and downloaded once it is whole', async () => {
    const at = page(), store = fileStore(at);
    const place = await store.open('a/b.txt', {size: 4});
    await store.write(place, 2, bytes(51, 52));
    const gap = await store.open('gap.txt', {size: 4});
    await store.write(gap, 2, bytes(51, 52));
    await assert.rejects(store.finish(gap), /missing/);
    assert.equal(at.made.length, 0);
    await store.write(place, 0, bytes(49, 50));
    assert.equal(await store.finish(place, {type: 'text/plain'}), null);
    const [link] = at.made;
    assert.deepEqual([link.download, link.clicked, link.blob.type], ['a-b.txt', 1, 'text/plain']);
    assert.equal(await text(link.blob), '1234');
});

test('a large file collects on the disk of the browser, and a closed tab leaves nothing', async () => {
    const shelf = storage(), at = page({navigator: shelf.navigator}), store = fileStore(at);
    shelf.disk.set('left by a tab that crashed', bytes(1));
    shelf.disk.set('of another open tab', bytes(1));
    shelf.held.add('rusty-gui-files/of another open tab');
    const place = await store.open('film.mp4', {size: 100 << 20});
    assert.deepEqual(shelf.disk.size, 2);
    assert(shelf.disk.has('of another open tab'));
    await store.write(place, 0, bytes(49));
    const film = await store.finish(place, {keep: true, type: 'video/mp4'});
    assert.deepEqual([film.name, film.size, film.type], ['film.mp4', 1, 'video/mp4']);
    assert.equal(at.made.length, 0, 'kept, not downloaded');
    store.forget(film.file);
    const other = await store.open('unknown size');
    await store.discard(other);
    await new Promise(setImmediate);
    assert.deepEqual([...shelf.disk.keys()], ['of another open tab']);
    assert.equal(shelf.held.size, 1);
});

test('without room on the disk it falls back to memory', async () => {
    const shelf = storage({fails: true}), at = page({navigator: shelf.navigator}), store = fileStore(at);
    const place = await store.open('big', {size: 100 << 20});
    await store.write(place, 0, bytes(49));
    await store.finish(place);
    assert.equal(await text(at.made[0].blob), '1');
    assert.equal(shelf.disk.size, 0);
});

test('a browser that asks where a file goes writes it there', async () => {
    const written = [];
    let answer = async () => ({
        async createWritable() { return {write: async one => { written.push(one.position); }, close: async () => {}}; },
        async getFile() { return new Blob(['ab']); },
    });
    const at = page({showSaveFilePicker: options => answer(options)}), store = fileStore(at);
    const place = await store.open('a.bin', {size: 2, ask: true});
    await store.write(place, 0, bytes(97, 98));
    await store.finish(place);
    assert.deepEqual(written, [0]);
    assert.equal(at.made.length, 0, 'it is there already');
    answer = async () => { throw new DOMException('no', 'AbortError'); };
    assert.equal(await store.open('a.bin', {ask: true}), null);
    answer = async () => { throw new DOMException('a frame of another site', 'SecurityError'); };
    assert(await store.open('a.bin', {size: 2, ask: true}));
});

test('dropped folders are left out', () => {
    const store = fileStore(page());
    const item = (name, isDirectory) => ({kind: 'file', webkitGetAsEntry: () => ({isDirectory}), getAsFile: () => new File(['x'], name)});
    const rows = store.dropped({items: [item('folder', true), item('a.txt', false)], files: []});
    assert.deepEqual(rows.map(row => row.name), ['a.txt']);
});

test('the application is answered after its request returned, with what went wrong too', async () => {
    const store = fileStore(page()), answers = [];
    const request = fileRequests(store, (number, ok, data) => answers.push([number, ok, new TextDecoder().decode(data)]));
    const {file} = store.add(new File(['hello'], 'a.txt'));
    const none = new Uint8Array();
    request(1, 2, file, 1, 3, none);
    request(2, 2, 999, 0, 1, none);
    request(3, 77, 0, 0, 0, none);
    request(0, 3, file, 0, 0, none);
    assert.deepEqual(answers, []);
    await new Promise(done => setTimeout(done, 5));
    answers.sort((a, b) => a[0] - b[0]);
    assert.deepEqual(answers, [[1, true, 'ell'], [2, false, 'The file is gone. Choose it again.'], [3, false, 'This page cannot do that.']]);
});
