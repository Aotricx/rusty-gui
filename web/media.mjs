// Sound and video of one surface. Rust tells each element what to do and shows its picture as a part
// of the scene, so menus, focus rings and dialogs lie over it as over anything else.

const VIDEO = 2; // HAVE_CURRENT_DATA

// `files` is the store of files.mjs. `wake` tells the application that something changed by itself,
// such as the end of a film or a press on a key of the headphones.
export function mediaStore(files, wake, page = globalThis) {
    const all = new Map();

    function close(id) {
        const one = all.get(id);
        if (!one) return;
        all.delete(id);
        one.closed = true;
        const {element} = one;
        if (one.waits !== undefined) element.cancelVideoFrameCallback?.(one.waits);
        element.pause();
        // Without a source the browser lets go of the decoder and the file.
        element.removeAttribute('src');
        element.load();
        if (one.url) page.URL.revokeObjectURL(one.url);
        one.settle?.();
    }
    function count(one) {
        const {element} = one;
        if (!element.requestVideoFrameCallback) return;
        const next = () => {
            one.frame++;
            one.waits = element.requestVideoFrameCallback(next);
            if (element.paused) wake();
        };
        one.waits = element.requestVideoFrameCallback(next);
    }
    // Recordings made in a browser do not say how long they are until somebody goes to their end.
    function measure(one) {
        const {element} = one;
        return new Promise(done => {
            const end = () => {
                if (element.duration === Infinity) return;
                element.removeEventListener('durationchange', end);
                page.clearTimeout(patience);
                element.currentTime = 0;
                done();
            };
            // A broadcast has no end.
            const patience = page.setTimeout(() => {
                element.removeEventListener('durationchange', end);
                if (!one.closed) element.currentTime = 0;
                done();
            }, 3000);
            element.addEventListener('durationchange', end);
            element.currentTime = 1e9;
        });
    }
    // Resolves when it is known what is in it. `file` is a number of the store, or 0 for `address`.
    async function open(id, file, address) {
        const element = page.document.createElement('video');
        const one = {element, frame: 0, ready: false, failed: false};
        all.set(id, one);
        // Phones would take a playing film out of the page.
        element.playsInline = true;
        element.preload = 'auto';
        const blob = file ? files.get(file) : null;
        if (file && !blob) { one.failed = true; throw Error('The file is gone. Choose it again.'); }
        await new Promise((done, fail) => {
            one.settle = done;
            element.addEventListener('loadedmetadata', done, {once: true});
            element.addEventListener('error', () => {
                one.failed = true;
                fail(Error('This browser cannot play the file.'));
                wake();
            });
            element.src = blob ? (one.url = page.URL.createObjectURL(blob)) : address;
        });
        if (one.closed) return;
        if (element.duration === Infinity && blob) await measure(one);
        if (one.closed) return;
        for (const name of ['play', 'pause', 'ended', 'seeked', 'waiting', 'playing', 'loadeddata', 'durationchange'])
            element.addEventListener(name, wake);
        count(one);
        one.ready = true;
        if (one.wanted) play(one);
        // An iPhone loads no picture before the film plays, unless somebody goes to a place in it.
        else if (element.readyState < VIDEO && !element.currentTime) element.currentTime = 0.001;
    }
    function play(one) {
        one.wanted = true;
        // Safari wants this inside the press, also while the file still opens. The promise fails when
        // the browser refuses, or when a pause comes at once.
        one.element.play()?.catch?.(() => { if (one.ready) { one.wanted = false; wake(); } });
    }
    function flags(one) {
        const {element} = one;
        if (one.failed) return 16;
        if (!one.ready) return 0;
        const waits = element.seeking || (!element.ended && element.readyState < VIDEO + +!element.paused);
        return 1 + 2 * !element.paused + 4 * waits + 8 * element.ended;
    }
    // The numbers are those of mobile/ABI.md. Runs inside the module, so it calls nothing back.
    function act(id, what, value) {
        const one = all.get(id);
        if (!one) return 0;
        const {element} = one;
        switch (what) {
        case 1: play(one); return 0;
        case 2: one.wanted = false; element.pause(); return 0;
        case 3: element.currentTime = value; return 0;
        // iPhones keep the volume to the buttons at their side, and know only mute.
        case 4: element.volume = value; element.muted = value === 0; return 0;
        case 5: element.defaultPlaybackRate = element.playbackRate = value; return 0;
        case 6: close(id); return 0;
        case 10: return flags(one);
        case 11: return one.ready ? element.currentTime : 0;
        case 12: return Number.isFinite(element.duration) ? element.duration : -1;
        case 13: return element.videoWidth;
        case 14: return element.videoHeight;
        // Without a call for each picture the time says when there may be another one.
        case 15: return element.requestVideoFrameCallback ? one.frame : Math.floor(element.currentTime * 60) + element.readyState / 8;
        default: return 0;
        }
    }
    return {
        open, act,
        picture(id) {
            const one = all.get(id);
            return one?.ready && one.element.readyState >= VIDEO ? one.element : undefined;
        },
        has: id => all.has(id),
        clear() { for (const id of [...all.keys()]) close(id); },
    };
}
