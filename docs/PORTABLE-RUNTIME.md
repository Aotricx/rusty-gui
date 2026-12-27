# Browser scheduling

An interactive root can be an `ApplicationHost<A>` mounted as a widget in `PortableHost`. The default browser driver uses a single event-loop thread. Rust's [wasm32-unknown-unknown target](https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-unknown.html) lacks the desktop thread and clock facilities, so this driver uses a browser clock, the existing future executor and timer heap, and explicit host wakes.

## Application contract

- Use `rusty_gui::runtime::Instant` for timestamps supplied by timers, subscriptions, key bindings, and gesture recognition. It aliases `std::time::Instant` on native targets and uses `performance.now()` on the browser. These timestamps have no calendar meaning.
- `Task::perform` futures are polled when first queued and again after a wake. The runtime coalesces repeated wakes. `Task::after` and `Subscription::every` share a deadline queue. A suspended tab receives one firing per overdue periodic subscription on resume, then resumes at its next interval.
- Browser turns alternate between due timers, ready futures, and queued closures. `RuntimeConfig` bounds the work and mailbox turns. A callback in progress cannot be preempted. Keep callbacks and individual polls short. In particular, `Task::blocking` runs cooperatively **on the browser thread**. It does not offload work to a Web Worker. Use asynchronous browser services or a separate Worker for slow operations.
- Let the event loop drive the host. Browser mailbox waits return immediately. `run_until` checks the predicate after draining available work and returns to the caller. Custom loops using an executor, pool or timer directly must call `run_ready`, `run_pending` or `poll_once` respectively. The standard host does this automatically.
- The driver installs the mailbox wake hook. Custom hooks replace it and must schedule equivalent work. The host must complete an initial layout before waiting for more input.

## Host boundary

The browser supplies two `env` imports for runtime scheduling.

| Import | Contract |
| --- | --- |
| `rg_now_ms() -> f64` | Monotonic milliseconds since the document's time origin |
| `rg_wake_after(delay_ms: f64)` | Schedule a future event-loop turn after this delay. Keep the earliest outstanding wake and never call back into the module synchronously. |

Code that asks for the date or time of day also imports `rg_epoch_days() -> f64` (whole days since 1970-01-01 on the clock of the person) or `rg_epoch_ms() -> f64` (milliseconds since it).

Code that uses `platform::saved` also imports these two. Keys and texts are UTF-8.

| Import | Contract |
| --- | --- |
| `rg_saved_read(key, key_len, out, room) -> i32` | Return how many bytes the text saved under the key has, or -1 without one. Write it to `out` when `room` is enough |
| `rg_saved_write(key, key_len, ptr, len) -> i32` | Keep the text until the next visit and return 1, or 0 when the browser does not |

Code that uses `offscreen::Painting` also imports these three. The host keeps a canvas for each `id`.

| Import | Contract |
| --- | --- |
| `rg_painting_paint(id, w, h, scale, start, ptr, len)` | Play the command stream at `ptr` into the canvas of `w` by `h` pixels, with `scale` pixels for each logical one. Fill it with the background of the stream when `start` is 1, otherwise paint over what is there. Return when the pixels are finished, so that a clock around the call says what it cost |
| `rg_painting_light(id, part, wide, high, out) -> i32` | Write the mean light of parts of `part` pixels as `wide * high` RGBA values, linear and not as color numbers. Return 0 when the browser does not give back what was painted |
| `rg_painting_drop(id)` | Give the canvas back |

Draw command 8 puts the canvas on the screen, pixel on pixel.

Code that draws words also imports this one.

| Import | Contract |
| --- | --- |
| `rg_letter(letter: u32, face: i32, em: f32, left: u32, above: u32, width: u32, height: u32, out: *mut u8) -> f32` | Paint one letter in a font of the browser, `em` pixels large, on a line `above` pixels below the top, and write how much of each pixel it covers, one byte each. Return its width. Only measure when `out` is 0. `face` is the CSS weight, plus 1024 for monospaced, 2048 for italic, 4096 for a font with serifs and 8192 for one without. Words on something that turns ask for this, and a PDF whose fonts are not in the file |

Code that uses `files`, `media::Player` or `pdf` also imports these. The [portable ABI](../mobile/ABI.md#requests) has their numbers.

| Import | Contract |
| --- | --- |
| `rg_request(number, what, id, a: f64, b: f64, ptr, len)` | Begin work on files, or wait, or open a film. Copy the data, return at once and answer later with event 30 |
| `rg_media(id, what, value: f64) -> f64` | Tell a player what to do, or ask it one number |

The supplied host sends event 28 for a runtime wake, including when animation is idle. The driver rechecks deadlines so an early wake cannot fire a timer early. When a turn finishes with nothing ready, it requests only the next deadline. With no remaining deadlines it stops requesting work. Presentation uses the browser's frame clock and only runs for invalidated surfaces.

## Verification

With `wasm32-unknown-unknown` installed, run from the repository root.

```sh
RUSTY_GUI_LOCAL=1 ./scripts/dev.sh cargo build --target wasm32-unknown-unknown --example web_runtime --release
node tests/web_runtime.mjs
```

The test instantiates the actual module with a controlled monotonic clock. It renders a reactive application, polls a self-waking future, wakes a parked future, coalesces mailbox events, advances one-shot and periodic timers, skips missed intervals, checks cancellation and idle behavior, and verifies the portable host's wake-to-paint path.
