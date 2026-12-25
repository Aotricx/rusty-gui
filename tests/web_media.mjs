// Films of a page, without a browser: a small fake of its video element.
import assert from 'node:assert/strict';
import test from 'node:test';
import {mediaStore} from '../web/media.mjs';

class Film extends EventTarget {
    paused = true; ended = false; seeking = false; readyState = 0;
    duration = NaN; currentTime = 0; videoWidth = 0; videoHeight = 0;
    plays = 0; refuses = false;
    play() {
        this.plays++;
        if (this.refuses) return Promise.reject(Error('NotAllowedError'));
        this.paused = false;
        return Promise.resolve();
    }
    pause() { this.paused = true; }
    load() {}
    removeAttribute(name) { delete this[name]; }
    requestVideoFrameCallback(next) { this.next = next; return 7; }
    cancelVideoFrameCallback(n) { this.cancelled = n; }
    tell(name) { this.dispatchEvent(new Event(name)); }
    loaded(duration = 12) {
        Object.assign(this, {duration, readyState: 4, videoWidth: 640, videoHeight: 360});
        this.tell('loadedmetadata');
    }
}
function page() {
    const at = {
        films: [], revoked: [], woken: 0,
        document: {createElement() { const film = new Film; at.films.push(film); return film; }},
        URL: {createObjectURL: () => 'blob:1', revokeObjectURL: url => at.revoked.push(url)},
        setTimeout: () => 1, clearTimeout() {},
    };
    at.store = mediaStore(new Map([[3, new Blob(['film'])]]), () => at.woken++, at);
    return at;
}
const flags = at => at.store.act(1, 10, 0);

test('a film opens, plays, moves and ends', async () => {
    const at = page(), opened = at.store.open(1, 3, '');
    const film = at.films[0];
    assert.equal(film.src, 'blob:1');
    assert.equal(flags(at), 0, 'not yet');
    film.loaded();
    await opened;
    assert.equal(flags(at), 1);
    assert.equal(at.store.picture(1), film);
    at.store.act(1, 1, 0);
    assert.equal(flags(at), 1 + 2);
    at.store.act(1, 3, 5.5);
    assert.deepEqual([11, 12, 13, 14].map(n => at.store.act(1, n, 0)), [5.5, 12, 640, 360]);
    const frame = at.store.act(1, 15, 0);
    film.next();
    assert.equal(at.store.act(1, 15, 0), frame + 1, 'a new picture');
    film.ended = film.paused = true;
    film.tell('ended');
    assert.equal(flags(at), 1 + 8);
    assert.equal(at.woken, 1);
});

test('a press on play while the file opens is not lost, and a refusal shows as a pause', async () => {
    const at = page(), opened = at.store.open(1, 3, '');
    const film = at.films[0];
    at.store.act(1, 1, 0);
    assert.equal(film.plays, 1, 'inside the press');
    film.refuses = true;
    film.paused = true;
    film.loaded();
    await opened;
    await new Promise(setImmediate);
    assert.equal(film.plays, 2);
    assert.equal(flags(at), 1);
    assert.equal(at.woken, 1, 'the button goes back');
});

test('what the browser cannot play and what is gone say so', async () => {
    const at = page(), opened = at.store.open(1, 3, '');
    at.films[0].tell('error');
    await assert.rejects(opened, /cannot play/);
    assert.equal(flags(at), 16);
    await assert.rejects(at.store.open(2, 99, ''), /Choose it again/);
});

test('a recording without a length gets one', async () => {
    const at = page(), opened = at.store.open(1, 3, '');
    const film = at.films[0];
    film.loaded(Infinity);
    await new Promise(setImmediate);
    assert.equal(film.currentTime, 1e9);
    film.duration = 8;
    film.tell('durationchange');
    await opened;
    assert.deepEqual([film.currentTime, at.store.act(1, 12, 0)], [0, 8]);
});

test('a closed film gives back its file and its decoder', async () => {
    const at = page(), opened = at.store.open(1, 3, '');
    at.films[0].loaded();
    await opened;
    at.store.act(1, 6, 0);
    assert.deepEqual([at.films[0].src, at.films[0].cancelled, at.revoked], [undefined, 7, ['blob:1']]);
    assert.equal(at.store.has(1), false);
    assert.equal(flags(at), 0);
});
