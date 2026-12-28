// A shadow put together from a small one looks like the one the browser blurs itself. In a real
// browser, since each has its own blur.
import assert from 'node:assert/strict';

/** `page` stands at an address that serves `scene.mjs` beside it. */
export async function checkShadow(page) {
    const cases = {
        'a card': {box: [40, 40, 300, 200], radii: [8, 8, 8, 8], move: [0, 4], blur: 16, spread: 0},
        'the glow of the chosen chat': {box: [40, 40, 300.4, 200.3], radii: [12, 12, 4, 4], move: [0, 0], blur: 12, spread: 4},
        'one far below': {box: [60, 30, 260, 120], radii: [0, 0, 0, 0], move: [10, 60], blur: 8, spread: -2},
        'a ring': {box: [60, 30, 260, 120], radii: [6, 6, 6, 6], move: [0, 0], blur: 0, spread: 3},
        'a chart tooltip': {box: [50, 50, 125, 71], radii: [8, 8, 8, 8], move: [0, 6], blur: 18, spread: 0},
        'a small one': {box: [50, 50, 24, 18], radii: [6, 6, 6, 6], move: [0, 2], blur: 20, spread: 0},
    };
    for (const [name, shadow] of Object.entries(cases)) {
        const [worst, seen] = await page.evaluate(async ({box, radii, move, blur, spread}) => {
            const {renderer} = await import('./scene.mjs');
            const scale = 2, wide = 400, high = 300, [x, y, w, h] = box, color = 0x90205080;
            const pen = () => {
                const canvas = document.createElement('canvas');
                canvas.width = wide * scale;canvas.height = high * scale;
                return canvas.getContext('2d', {alpha: false});
            };
            const stream = new DataView(new ArrayBuffer(100));
            stream.setUint32(0, 0xffffffff, true);
            [2, 96].forEach((v, n) => stream.setUint32(4 + n * 4, v, true));
            [0, 0, wide, high, ...box, ...radii].forEach((v, n) => stream.setFloat32(12 + n * 4, v, true));
            stream.setUint32(4 + 14 * 4, color, true);
            [...move, blur, spread].forEach((v, n) => stream.setFloat32(4 + (16 + n) * 4, v, true));
            const ours = pen(), theirs = pen();
            const paint = renderer(ours, () => '');
            // The second time it comes from what was kept.
            for (let n = 0; n < 2; n++) paint(stream.buffer, 0, 100, scale, {});
            theirs.fillStyle = '#fff';theirs.fillRect(0, 0, wide * scale, high * scale);
            theirs.scale(scale, scale);
            theirs.beginPath();theirs.roundRect(x, y, w, h, radii);theirs.rect(0, 0, wide, high);theirs.clip('evenodd');
            theirs.shadowColor = '#20508090';theirs.shadowBlur = blur * scale;
            theirs.shadowOffsetX = (move[0] + 1000) * scale;theirs.shadowOffsetY = move[1] * scale;
            theirs.beginPath();
            theirs.roundRect(x - spread - 1000, y - spread, w + 2 * spread, h + 2 * spread, radii.map(r => Math.max(0, r + spread)));
            theirs.fill();
            const [a, b] = [ours, theirs].map(c => c.getImageData(0, 0, wide * scale, high * scale).data);
            let worst = 0, seen = 255;
            for (let i = 0; i < a.length; i++) {
                worst = Math.max(worst, Math.abs(a[i] - b[i]));
                seen = Math.min(seen, a[i]);
            }
            return [worst, seen];
        }, shadow);
        assert.ok(seen < 250, name + ' is missing');
        assert.ok(worst <= 12, name + ' is off by ' + worst + ' of 255');
    }
}
