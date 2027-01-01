// Real wasm32 module with a controllable monotonic clock. No timer sleeps.
import { readFile } from "node:fs/promises";
import assert from "node:assert/strict";

// This app plays no media and moves no files, so it must never ask the page for either.
const unused = (name) => () => assert.fail(`${name} is not used here`);
let now = 0;
let next = Infinity;
let wakes = 0;
const { instance } = await WebAssembly.instantiate(await readFile(
  process.argv[2] ?? "target/wasm32-unknown-unknown/release/examples/web_runtime.wasm"
), { env: {
  rg_now_ms: () => now,
  rg_epoch_days: () => 20000,
  rg_epoch_ms: () => 20000 * 86400000,
  rg_request: unused("rg_request"),
  rg_scene3d:()=>0,
  rg_media: unused("rg_media"),
  rg_letter: unused("rg_letter"),
  rg_wake_after(ms) {
    assert.ok(ms >= 0 && Number.isFinite(ms), "finite wake request");
    wakes += 1;
    next = Math.min(next, now + ms);
  }
}});
// The clock reads that trap on wasm32 when they go through SystemTime.
assert.equal(instance.exports.wall_clock_reads(), 20000n * 86400n);
// A direct pointer event on wasm must use the host clock, including at startup.
assert.equal(instance.exports.pointer_timestamp(), 0n);
function render(at) {
  now = at;
  next = Infinity;
  return instance.exports.render_count();
}
assert.equal(render(0), 3);
assert.equal(next, 25);
assert.equal(render(24), 3);
assert.equal(instance.exports.pointer_timestamp(), 24n);
assert.equal(next, 25);
assert.equal(render(25), 13);
assert.equal(next, 50);
assert.equal(render(50), 113);
assert.equal(next, 100);
assert.equal(render(100), 213);
assert.equal(next, Infinity);
assert.equal(render(1e6), 213);
assert.equal(next, Infinity);
// A parked future and an empty mailbox must remain idle until a real external wake.
instance.exports.schedule_external();
assert.equal(next, now);
assert.equal(render(now), 213);
assert.equal(next, Infinity);
wakes = 0;
instance.exports.wake_external();
assert.equal(next, now);
assert.equal(wakes, 1);
assert.equal(render(now), 220);
assert.equal(next, Infinity);
wakes = 0;
instance.exports.mailbox();
assert.equal(next, now);
assert.equal(wakes, 1);
assert.equal(render(now), 222);
assert.equal(next, Infinity);

// A suspended tab should coalesce the missed periodic callbacks on resume.
instance.exports.reset();
assert.equal(render(now), 3);
assert.equal(render(now + 60000), 113);
assert.equal(next, now + 50);
assert.equal(render(next), 213);
assert.equal(next, Infinity);
// Exercise the real portable wake ABI without an armed animation tick.
assert.equal(instance.exports.portable_count(1), 3);
assert.equal(next, now + 25);
now = next;
next = Infinity;
assert.equal(instance.exports.portable_count(0), 13);
assert.equal(next, now + 25);
console.log("Reactive WASM app rendered, processed tasks, canceled its interval and went idle.");
