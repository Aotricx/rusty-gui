// The files of one surface: those a person chose or dropped, and those the application saves.
// Rust and scripts of the page use the same store, so a script can fill a file without its bytes
// ever passing through the application.

// Above this a download collects on the disk of the browser instead of in its memory.
const IN_MEMORY = 16 << 20;
// Folder of the browser's private storage, and what the locks on its files are called.
const SHELF = 'rusty-gui-files';

export function fileStore(page = globalThis) {
    const files = new Map(), places = new Map(), freed = new Map(), locks = new Set();
    let last = 0, field, closed = false;
    const doc = page.document;

    function add(blob, name = blob.name) {
        files.set(++last, blob);
        return {file: last, name: String(name || ''), size: blob.size, type: blob.type || ''};
    }
    function forget(id) {
        files.delete(id);
        freed.get(id)?.();
        freed.delete(id);
    }
    function named(map, id) {
        const found = map.get(id);
        if (!found) throw Error('The file is gone. Choose it again.');
        return found;
    }

    // A phone opens its menu beside the field, so the field goes where the finger was.
    let finger = [0, 0];
    const lifted = e => { finger = [e.clientX, e.clientY]; };
    page.addEventListener?.('pointerup', lifted, {capture: true, passive: true});

    // The files a person picks, before the store has them. `camera` takes a picture instead.
    // Browsers show the dialog only while a press or key counts, so nothing is waited for before it.
    function pick({many = true, kinds = '', camera = false} = {}) {
        field?.remove();
        // Kept here, or a browser may forget the field while the person still chooses.
        const one = field = doc.createElement('input');
        one.type = 'file';
        one.multiple = many && !camera;
        one.accept = kinds;
        if (camera) one.capture = 'environment';
        one.tabIndex = -1;
        one.ariaHidden = 'true';
        const [x, y] = finger;
        one.style.cssText = `position:fixed;left:${x}px;top:${y}px;width:1px;height:1px;opacity:0;pointer-events:none`;
        doc.body?.append(one);
        return new Promise((done, fail) => {
            const end = all => { one.remove(); done(all); };
            one.addEventListener('change', () => end([...one.files]));
            one.addEventListener('cancel', () => end([]));
            try { one.click(); } catch (error) { one.remove(); fail(error); }
        });
    }
    async function choose(options) {
        return (await pick(options)).map(file => add(file));
    }
    async function read(id, at, length) {
        const bytes = await named(files, id).slice(at, at + length).arrayBuffer();
        return new Uint8Array(bytes);
    }

    // The browser's private storage. A tab holds a lock for each of its files, so files of a tab
    // that is gone are known and swept. Sandboxed frames and private windows may have no storage.
    async function shelf() {
        const {storage, locks: held} = page.navigator ?? {};
        if (!storage?.getDirectory || !held?.request) return null;
        const root = await storage.getDirectory();
        const folder = await root.getDirectoryHandle(SHELF, {create: true});
        for await (const name of folder.keys()) {
            await held.request(SHELF + '/' + name, {ifAvailable: true}, async lock => {
                if (lock) await folder.removeEntry(name).catch(() => {});
            });
        }
        return {folder, held};
    }
    async function shelved() {
        const found = await shelf();
        if (!found) return null;
        const {folder, held} = found;
        const name = page.crypto.randomUUID();
        let free;
        await new Promise((ready, fail) => {
            held.request(SHELF + '/' + name, () => new Promise(done => { free = done; ready(); })).catch(fail);
        });
        locks.add(free);
        const remove = async () => {
            // A browser may hold the file for a moment after its last write. What still stays after
            // five seconds goes with the next sweep.
            for (let tries = 50; tries; tries--) {
                try { await folder.removeEntry(name); break; }
                catch (error) {
                    if (error?.name === 'NotFoundError' || tries === 1) break;
                    await new Promise(again => page.setTimeout(again, 100));
                }
            }
            locks.delete(free);
            free();
        };
        try {
            const handle = await folder.getFileHandle(name, {create: true});
            const out = await handle.createWritable();
            return {
                write: (at, data) => out.write({type: 'write', position: at, data}),
                async finish(type) {
                    await out.close();
                    const file = await handle.getFile();
                    return {blob: type ? file.slice(0, file.size, type) : file, remove};
                },
                async discard() {
                    await out.abort().catch(() => {});
                    await remove();
                },
            };
        } catch (error) {
            // Safari before 26 cannot write here from a page.
            await remove();
            throw error;
        }
    }
    // Each part becomes a blob, which most browsers put on the disk when there are many.
    function held() {
        const parts = new Map();
        return {
            write(at, data) { parts.set(at, new Blob([data])); },
            finish(type) {
                const row = [...parts].sort((a, b) => a[0] - b[0]);
                let end = 0;
                for (const [at, part] of row) {
                    if (at !== end) throw Error('A part of the file is missing.');
                    end += part.size;
                }
                return {blob: new Blob(row.map(([, part]) => part), {type: type || ''}), remove() {}};
            },
            discard() { parts.clear(); },
        };
    }
    // Chrome and Edge ask where a file goes, and write it there. `null` when the person gave up.
    async function asked(name) {
        let handle;
        try { handle = await page.showSaveFilePicker({suggestedName: name}); }
        catch (error) {
            if (error?.name === 'AbortError') return null;
            throw error;
        }
        const out = await handle.createWritable();
        return {
            there: true,
            write: (at, data) => out.write({type: 'write', position: at, data}),
            async finish() {
                await out.close();
                return {blob: await handle.getFile(), remove() {}};
            },
            async discard() { await out.abort().catch(() => {}); },
        };
    }

    // Where a file called `name` collects. `size` is -1 when it is unknown.
    async function open(name, {size = -1, ask = false} = {}) {
        let place;
        if (ask && page.showSaveFilePicker) {
            try {
                place = await asked(name);
                if (!place) return null;
            } catch { /* A frame of another site may not ask. It becomes a download. */ }
        }
        if (!place && (size < 0 || size > IN_MEMORY)) place = await shelved().catch(() => null);
        place ??= held();
        place.name = String(name || 'download').replace(/[/\\]/g, '-');
        if (closed) { place.discard(); throw Error('Stopped'); }
        places.set(++last, place);
        return last;
    }
    async function write(id, at, data) {
        try { await named(places, id).write(at, data); }
        catch (error) {
            throw error?.name === 'QuotaExceededError' ? Error('The browser has no room left for this file.') : error;
        }
    }
    function download(blob, name) {
        const link = doc.createElement('a');
        link.download = name;
        link.href = page.URL.createObjectURL(blob);
        link.click();
        page.setTimeout(() => page.URL.revokeObjectURL(link.href), 60_000);
    }
    // Hands the file to the person, or keeps it for the application.
    async function finish(id, {keep = false, type = ''} = {}) {
        const place = named(places, id);
        places.delete(id);
        let done;
        try { done = await place.finish(type); }
        catch (error) { await place.discard(); throw error; }
        if (keep) {
            const row = add(done.blob, place.name);
            freed.set(row.file, done.remove);
            return row;
        }
        // A file of the private storage stays until the page closes: nothing says when the browser
        // has copied it.
        if (!place.there) download(done.blob, place.name);
        return null;
    }
    function discard(id) {
        const place = places.get(id);
        places.delete(id);
        return place?.discard();
    }
    function dropped(transfer) {
        const items = [...transfer.items ?? []].filter(item => item.kind === 'file');
        // A folder comes as a file that cannot be read.
        const rows = items.filter(item => !item.webkitGetAsEntry?.()?.isDirectory).map(item => item.getAsFile());
        return (items.length ? rows.filter(Boolean) : [...transfer.files]).map(file => add(file));
    }
    function clear() {
        closed = true;
        for (const id of [...places.keys()]) discard(id);
        for (const id of [...files.keys()]) forget(id);
        for (const free of locks) free();
        locks.clear();
        page.removeEventListener?.('pointerup', lifted, {capture: true});
        field?.remove();
        field = undefined;
    }
    return {add, forget, get: id => files.get(id), pick, choose, read, open, write, finish, discard, dropped, clear};
}

// Answers what the application asks about files. `reply(number, ok, data)` is never called before
// the request has returned, because the module cannot be entered twice.
export function fileRequests(store, reply, page = globalThis) {
    const encoder = new TextEncoder(), decoder = new TextDecoder();
    const json = value => encoder.encode(JSON.stringify(value));
    const none = new Uint8Array();
    async function work(what, id, a, b, data) {
        const text = () => decoder.decode(data);
        switch (what) {
        case 1: return json(await store.choose({many: a !== 0, kinds: text()}));
        case 2: return store.read(id, a, b);
        case 3: store.forget(id); return none;
        case 4: {
            const place = await store.open(text(), {size: a, ask: b !== 0});
            return encoder.encode(place === null ? '' : String(place));
        }
        case 5: await store.write(id, a, data); return none;
        case 6: {
            const row = await store.finish(id, {keep: b !== 0, type: text()});
            return row ? json([row]) : none;
        }
        case 7: await store.discard(id); return none;
        case 8: await new Promise(done => page.setTimeout(done, a)); return none;
        default: throw Error('This page cannot do that.');
        }
    }
    return (number, what, id, a, b, data) => {
        work(what, id, a, b, data).then(
            answer => { if (number) reply(number, true, answer); },
            error => { if (number) reply(number, false, encoder.encode(String(error?.message || error))); });
    };
}
