# Portable host ABI v1

One native UI thread owns an instance. A browser mount owns its own WebAssembly instance. The application exports C symbols via `export_portable!`. Use 32-bit integer arguments, 32-bit floats for coordinates and immutable byte pointers for outputs. Keep the runtime and host from the same build together.

## Lifecycle and ownership

1. The platform supplies `float rg_measure(const uint8_t *utf8, int len, float size, int face)` for logical width using its drawing font. `face` is the weight (400, 500, 600 or 700), plus 1024 for monospaced text and 2048 for italic text. The callback may read the bytes synchronously. Never retain them or reenter Rust. WebAssembly also imports `env.rg_epoch_days()` for UTC days since the Unix epoch, and the [runtime clock and wake callbacks](../docs/PORTABLE-RUNTIME.md).
2. Optionally fill the UTF-8 buffer returned by `rg_route(length)` before `rg_init(dark,reduced)`. The limit is 1024 bytes. The sample defaults to Controls. Then call `rg_resize(width,height,scale,compact)` with logical points, dp or CSS pixels.
3. For text events, copy UTF-8 bytes into `rg_buffer(length)` immediately before `rg_event(kind,x,y,a,b,mods)`. A null pointer rejects a nonempty request. The input limit is 1 MiB. No trailing NUL is needed. Get the WebAssembly memory view **after** asking for storage, since allocating can detach the previous view.
4. Resize and event calls return a bitmask. Bit 0 means handled, bit 1 requests painting, bit 2 requests the next display tick, bit 3 indicates an editor with a caret in the last layout and bit 4 (only from `rg_event`) means a press or key made a widget copy: read `rg_clip` and write the system clipboard before returning from the gesture. Call `rg_frame()` to present pending work. Its bit 1 indicates a new scene. Read `rg_data()` for `rg_size()` bytes. The scene, texture and semantics data are borrowed through the current frame. Never mutate or free returned bytes. In JavaScript reacquire memory views after any allocating call.
5. Call `rg_destroy()` when the mount closes. Discard all pointers, cached texture handles, editor tokens and revisions.

## Events

The modifier mask uses Shift 1, Control 2, Alt 4, Meta 8 and keypad location 16 for key presses. Pointer coordinates are absolute. Scroll deltas advance the viewport in logical units.

| Kind | Input | Additional data |
| --- | --- | --- |
| 0 | Display tick | a = elapsed milliseconds |
| 1, 2, 3 | Move, down, up | a = left 0, middle 1, right 2 |
| 4, 5, 6 | Scroll, begin, end | a = dx and b = dy for scroll |
| 7, 8 | Key down, up | DOM logical key in buffer |
| 9 | Text input | UTF-8 in buffer |
| 10–13 | Start composition, preedit, commit, cancel | Preedit or commit in buffer |
| 14, 15 | Focus lost, gained | |
| 16, 17 | Accessible press, replace text | a = node ID, replacement in buffer |
| 18, 19 | Context menu, multiple click | a = button, b = count |
| 20 | Reduced motion | a = boolean |
| 21 | Accessible focus | a = node ID |
| 22 | Magnify | a = relative delta |
| 23–25 | Paste, copy, cut | Paste in buffer, output through rg_clip and rg_clip_size |
| 26, 27 | Accessible increment, decrement | a = node ID |
| 28 | Runtime wake | Dispatch even if display ticks are idle |
| 29 | Piece of a large paste | UTF-8 bytes in buffer, split anywhere. The next kind 23 appends its own buffer and pastes the whole. Over 16 MiB in pieces, the paste is dropped, so refuse it first |

For kinds 24 and 25, pass the Control bit in `mods` when the person typed Ctrl+C or Ctrl+X, so a terminal receives the control byte when it has nothing to copy. Pass 0 for menu and Command copies, which never type into a program.

## Semantics and input

`rg_access_revision()` changes on a new JSON snapshot. Read `rg_access()` and `rg_access_size()` for a UTF-8 array with id, role, label, x, y, w, h, disabled, focused, value, interactive and optional checked and pressed (true, false or `"mixed"`), selected, expanded, description, and now, min and max for ranged values. Array order is reading order. Use the published IDs only with the corresponding snapshot.

`rg_caret(0)` and `rg_caret(1)` return logical position or -1. `rg_editor_id()` is a session token. Reject old connections when it changes. Zero indicates no eligible text context. `rg_document_revision()` changes when the document or selection changes. `rg_document()` and `rg_document_size()` supply committed UTF-8 text from participating plain editors up to 64 KiB. `rg_selection(0)` and `rg_selection(1)` give UTF-16 code unit offsets, or -1 without context. Keep provisional composition separate.

## Drawing

The stream starts with a little-endian ARGB background word. Each command has 24 four-byte words plus a possible payload padded to four bytes. Words 0 and 1 are unsigned kind and total byte length including padding. Words 2–5 are the floating-point clip rectangle (x, y, width, height). Words 6–9 are bounds in the same format unless specified below. Words 10–13 are corner radii clockwise from top left. Words 14 and 15 are packed ARGB colors. Words 16–21 are floats. Words 22 and 23 are unsigned. Coordinates already include translation.

| Kind | Operation | Details |
| --- | --- | --- |
| 1 | Quad | Fill 14, border 15, inside border width 16 |
| 2 | Shadow | Color 14, dx, dy, blur and spread 16–19 |
| 3 | Text | Top left 6–7, line height 9, color 14, size 16, face 17 (as for `rg_measure`), inline UTF-8 byte length 22 |
| 4 | Line | Start 6–7, end 8–9, color 14, width 16, round caps |
| 5 | Circle | Center 6–7, radius 8, color 14 |
| 6 | Image | Rounded clip, mapped rectangle 16–19, opacity 20, texture ID 21, pixel width and height 22–23 |
| 7 | Filled area | Box around it 6–9, color 14, corner count 22, corners as inline float pairs (x, y). It closes itself. Where it crosses itself, the winding number decides (nonzero) |
| 8 | Painting of a browser host | Clip and corners as for an image, place 16–19, opacity 20, number of the painting 22. Put it on whole pixels. Only WebAssembly sends it |

For nonzero texture IDs, look up pixels only on cache misses. Check `rg_texture_size(id)` against width × height × 4 before reading `rg_texture(id)`. Cache a platform-owned copy with bounded eviction. ID zero indicates inline pixels starting at byte 96. Pixel format is straight-alpha RGBA8.
