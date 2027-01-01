# Portable host ABI v1

One native UI thread owns an instance. A browser mount owns its own WebAssembly instance. The application exports C symbols via `export_portable!`. Use 32-bit integer arguments, 32-bit floats for coordinates and immutable byte pointers for outputs. Keep the runtime and host from the same build together.

## Lifecycle and ownership

1. The platform supplies `float rg_measure(const uint8_t *utf8, int len, float size, int face)` for logical width using its drawing font. `face` is the weight (400, 500, 600 or 700), plus 1024 for monospaced text and 2048 for italic text. Pages of a PDF in a browser also use 4096 for a book face and 8192 for a plain one. The callback may read the bytes synchronously. Never retain them or reenter Rust. WebAssembly also imports `env.rg_epoch_days()` for whole days since 1970-01-01 on the clock of the person, and the [runtime clock and wake callbacks](../docs/PORTABLE-RUNTIME.md).
2. An iOS or Android host first calls `rg_connect(request, media, wake)` with three functions of its own. `request` has the shape of `rg_request` and `media` that of `rg_media`, both below. `wake()` may come from any thread and asks for event 28 soon. A null pointer leaves out what the host does not offer.
3. Optionally fill the UTF-8 buffer returned by `rg_route(length)` before `rg_init(dark,reduced)`. The limit is 1024 bytes. The sample defaults to Controls. Then call `rg_resize(width,height,scale,compact)` with logical points, dp or CSS pixels. `rg_fit(width)` answers with the height that the whole application needs at that width, or 0 where it has none of its own. Ask after a frame, for a surface that grows with its content.
4. For text events, copy UTF-8 bytes into `rg_buffer(length)` immediately before `rg_event(kind,x,y,a,b,mods)`. A null pointer rejects a nonempty request. The input limit is 1 MiB. No trailing NUL is needed. Get the WebAssembly memory view **after** asking for storage, since allocating can detach the previous view.
5. Resize and event calls return a bitmask. Bit 0 means handled, bit 1 requests painting, bit 2 requests the next display tick, bit 3 indicates an editor with a caret in the last layout and bit 4 (only from `rg_event`) means a press or key made a widget copy: read `rg_clip` and write the system clipboard before returning from the gesture. Bit 5 says that the next tick may wait 80 ms, because only a caret blinks: sleep until then instead of waking for each frame of the display. Call `rg_frame()` to present pending work. Its bit 1 indicates a new scene. Read `rg_data()` for `rg_size()` bytes. The scene, texture and semantics data are borrowed through the current frame. Never mutate or free returned bytes. In JavaScript reacquire memory views after any allocating call.
6. Call `rg_destroy()` when the mount closes. Discard all pointers, cached texture handles, editor tokens and revisions.

While the flags say 4 and 32 but not 2, nothing moves and the host may wait `rg_rest_ms()` milliseconds, 40 to 1000, before the next tick. Whatever flags come meanwhile without 32 end the pause.

`rg_patches(1)` is for a host whose canvas keeps its last picture. Call it before the first `rg_resize`, and again when the canvas was lost. After a frame, `rg_areas_size()` then says how many areas are new and `rg_areas()` where they are, as four 32-bit floats each (x, y, width, height). `rg_data()` holds only the commands that touch them: cut the canvas to the areas, rounded outward to its pixels, and paint the background and the commands there. A size of 0 means that nothing is different, and -1 that all has to be painted, as after a resize. A host that does not call it gets whole pictures.

`rg_save()` asks the application for the words that bring it back to its place and answers with their length, `rg_saved()` with the bytes. Call them when the app goes to the background, let the system keep them, and give them back with event 36 after the next `rg_init`. They are empty when the application keeps nothing.

`rg_insets(top, right, bottom, left, keyboard)` tells how much of each side the system draws over, and how much of the lower end the keyboard covers. The surface itself stays as large as the screen. The answer has the bits of an event.

## Events

The modifier mask uses Shift 1, Control 2, Alt 4, Meta 8 and keypad location 16 for key presses. Pointer coordinates are absolute. Scroll deltas advance the viewport in logical units.

| Kind | Input | Additional data |
| --- | --- | --- |
| 0 | Display tick | a = elapsed milliseconds |
| 1, 2, 3 | Move, down, up | a = left 0, middle 1, right 2 |
| 4, 5, 6 | Scroll, begin, end | a = dx and b = dy for scroll |
| 7, 8 | Key down, up | DOM logical key in buffer |
| 9 | Text input | UTF-8 in buffer |
| 10–13 | Start composition, preedit, commit, cancel | Preedit or commit in buffer. For a preedit, b = the place of the caret in it counted from 1, 0 = its end. For a commit, a = 1 puts the text in place of the units x to y of the shared document, as when a keyboard corrects a word |
| 14, 15 | Focus lost, gained | |
| 16, 17 | Accessible press, replace text | a = node ID, replacement in buffer |
| 18, 19 | Context menu, multiple click | a = button, b = count |
| 20 | Reduced motion, or another look of the system | a = boolean. Call `rg_contrast(boolean)` before it, and before `rg_init`, when the person asked the system for more contrast |
| 21 | Accessible focus | a = node ID |
| 22 | Magnify | a = relative delta |
| 23–25 | Paste, copy, cut | Paste in buffer, output through rg_clip and rg_clip_size. For a copy a = 1 when a cut follows |
| 26, 27 | Accessible increment, decrement | a = node ID |
| 28 | Runtime wake | Dispatch even if display ticks are idle |
| 29 | Piece of a large paste | UTF-8 bytes in buffer, split anywhere. The next kind 23 appends its own buffer and pastes the whole. Over 16 MiB in pieces, the paste is dropped, so refuse it first |
| 30 | Answer to a request | x = 1 done, 0 failed; a = its number. The buffer holds the result, or why it failed in words for a person |
| 31 | Files or text dragged over or dropped | a = 0 entered, 1 over, 2 left, 3 dropped. After a drop the buffer holds `{"files":[{"file":number,"name":…,"size":bytes,"type":…}],"text":…}` |
| 32 | Finger held still | At its place. Bit 0 of the answer says a widget took it; then send its moves as kind 1 and its release as kind 3, both only once it moved. When nothing takes it, it counts as kind 18. A host with `rg_touch` never sends it |
| 33 | Look of the system | a = 1 dark, b = size of the text (1 is the usual one), x = 1 more contrast |
| 34 | Select | The units x to y of the shared document |
| 35 | Go back | a = 0 the gesture begins, 1 it moved to b (0 to 1), 2 it was given up, 3 done. Without bit 0 in the answer to 3 there was nothing to leave, so the app itself is next |
| 36 | Come back | The words of `rg_saved` in the buffer |
| 37 | Go to a place | A route in the buffer, as from a link or a notification while the app is open |

For kinds 24 and 25, pass the Control bit in `mods` when the person typed Ctrl+C or Ctrl+X, so a terminal receives the control byte when it has nothing to copy. Pass 0 for menu and Command copies, which never type into a program. A system can refuse a copy, for example when it is too long. So for a cut send 24 with a = 1 first, write the clipboard when something was copied, and send 25 only when that worked.

## Touch

A host of a touch screen passes each finger on as it is. Rust knows what is under it and decides what is a tap, a scroll, a hold or a drag, and what comes after the finger has left.

`rg_touch(id, phase, x, y, time_ms)` answers with the bits of an event. `id` names the finger while it is down. The time is that of the event, in milliseconds as a double.

| Phase | Meaning |
| --- | --- |
| 0, 1, 2, 3 | Down, moved, up, taken away by the system |
| 4 | The menu for selected text closed |
| 5 | Stop all scrolling |
| 6 | Show that menu, after everything was selected from it |
| 7 | Put the caret here, as a finger on the space bar steers it |
| 8 | A finger holds after `x` milliseconds. 500 when nothing is said. Android lets people choose it |

`rg_pen(pressure)` before an event says that it comes from a pen that presses this hard, from 0 to 1. Less than 0 is no pen. It stays until the next call. Widgets read it from `Event::pointer_info`.

A tap and a held finger belong to the control under the finger when it came down. If that has moved, it gets them at its new place. If it is gone or something covers it, nobody does.

`rg_touch_feel(1)` scrolls and selects as Android does, `rg_touch_feel(0)` as iOS. The system keeps what only it can draw. Read `rg_touch_info(n)` after every frame and after every finger that left:

| Number | Value |
| --- | --- |
| 0 | A menu for the selection is wanted 1, the magnifier 2, the text can be changed 4, something is selected 8, the last touch was a tap on text and asks for the keyboard 16, going back leaves something in the app 32, a control or a view such as a drawing has the fingers 64: a page around the picture must neither scroll nor zoom with them |
| 1–4 | The box around the selection: x, y, width, height |
| 5, 6 | What the magnifier shows |

`rg_view_at(x, y)` says with 1 that a drawing at this place zooms itself. A browser sends the pinch of a touchpad (the wheel with Ctrl, or the gesture events of Safari) there as event 22 and keeps its page as it is. Anywhere else the page zooms.

Open the keyboard only for 16, or scrolling would bring it back after a person closed it. A mouse or a trackpad goes through events 1 to 6 as on a computer.

## Semantics and input

`rg_access_revision()` changes on a new JSON snapshot. Read `rg_access()` and `rg_access_size()` for a UTF-8 array with id, role, label, x, y, w, h, disabled, focused, value, interactive and optional checked and pressed (true, false or `"mixed"`), selected, expanded, description, and now, min and max for ranged values. A row with `hush` belongs to a control that says the same: it can be found by a test, and a screen reader skips it. Array order is reading order. Also optional are keys (a shortcut), hint (the placeholder), readonly, required, invalid, secret, sort (`ascending`, `descending`, `other`) and in, the id of the group, list or table around the row. A screen with a dialog open publishes the dialog and what tells news. `rg_access_beyond(1)` adds what lies up to one screen outside a scrolled view: those rows have off, and the view has its box as view. Scroll there with the wheel when a screen reader reaches one. Use the published IDs only with the corresponding snapshot.

`rg_caret(0)`, `rg_caret(1)` and `rg_caret(2)` return the logical position and the height of the caret, or -1. `rg_editor_id()` is a session token. Reject old connections when it changes, and begin a new composition: a press or a lost focus in the middle of one accepts the text that is shown, where it was typed. Until the next event 10 Rust ignores what still comes of the old one. Zero indicates no eligible text context. `rg_document_revision()` changes when the document or selection changes. `rg_document()` and `rg_document_size()` supply the committed text around the caret, up to 8 KiB, or all of it when it is shorter. All offsets count from the beginning of that part. `rg_selection(0)` and `rg_selection(1)` give UTF-16 code unit offsets, or -1 without context. Keep provisional composition separate.

`rg_editor_kind()` says what is typed, so that the keyboard offers the right keys: 0 short text, 1 sentences, 2 a message (Enter sends, so the key of the keyboard for a new line sends Shift+Enter), 3 code, which nothing may correct, 4 a password, 5 an email address, 6 a web address, 7 a number, 8 a code from a message. It is -1 without a field.

## Drawing

The stream starts with a little-endian ARGB background word. Each command has 24 four-byte words plus a possible payload padded to four bytes. Words 0 and 1 are unsigned kind and total byte length including padding. Words 2–5 are the floating-point clip rectangle (x, y, width, height). Words 6–9 are bounds in the same format unless specified below. Words 10–13 are corner radii clockwise from top left. Words 14 and 15 are packed ARGB colors. Words 16–21 are floats. Words 22 and 23 are unsigned. Coordinates already include translation.

| Kind | Operation | Details |
| --- | --- | --- |
| 1 | Quad | Fill 14, border 15, inside border width 16 |
| 2 | Shadow | Color 14, dx, dy, blur and spread 16–19 |
| 3 | Text | Top left 6–7, line height 9, color 14, size 16, face 17 (as for `rg_measure`), inline UTF-8 byte length 22, and 23 is 1 when the text begins on the right (its first letter is Hebrew, Arabic or another script written from the right). Order the text by that direction and keep its left edge at word 6. Android and iOS find the same direction themselves, a browser canvas has to be told |
| 4 | Line | Start 6–7, end 8–9, color 14, width 16, round caps |
| 5 | Circle | Center 6–7, radius 8, color 14 |
| 6 | Image | Rounded clip, mapped rectangle 16–19, opacity 20, texture ID 21, pixel width and height 22–23 |
| 7 | Filled area | Box around it 6–9, color 14, corner count 22, corners as inline float pairs (x, y). It closes itself. Where it crosses itself, the winding number decides (nonzero) |
| 8 | Painting or film | Clip and corners as for an image, place 16–19, opacity 20, number of the painting or player 22. Put a painting on whole pixels. On a phone it is only ever a film: clear this area and put the view that shows the film behind it |

For nonzero texture IDs, look up pixels only on cache misses. Check `rg_texture_size(id)` against width × height × 4 before reading `rg_texture(id)`. Cache a platform-owned copy with bounded eviction. ID zero indicates inline pixels starting at byte 96. Pixel format is straight-alpha RGBA8.

### Browser canvas drawings

A Wasm host that can play all four commands below calls the optional export `rg_canvas_drawings()` before `rg_init`. Without that call only kinds 1–8 are sent. Native hosts need no changes.

For these commands, words 6–9 give the bounds **after** the transform. Words 10–15 hold the six floats of the Canvas 2D matrix (a, b, c, d, e, f). Apply the clip first, then the matrix and opacity 20. Draw in stream order.

| Kind | Operation | Details |
| --- | --- | --- |
| 9 | Illustration | Clip to the bounds as well. Each path starts with an ARGB word, a floating-point stroke width, its own six-float matrix and an unsigned verb count. Each unsigned verb is followed by float coordinate pairs. Move (0) and line (1) take one pair, quadratic (2) takes two, cubic (3) takes three, close (4) takes none. Zero width fills with nonzero winding. Strokes use round joins and caps. Preserve illustration colors as for images. |
| 10 | Transformed image | As for kind 6, with the original image rectangle in 16–19 and the matrix in place of the rounded clip. |
| 11 | Dots | Each dot has three floats (center x, center y, radius) and one ARGB word. |
| 12 | Banded area | Word 22 counts float pairs (x, y) in the outline. The remaining payload repeats top and bottom as floats and an ARGB fill word for each horizontal strip. The matrix scales and translates the chart. A positive stroke width in word 16 selects an open line with round joins and ends instead. Each color then covers a column from left to right along the x axis. |

## Requests

Work whose result comes later goes out as a request with a number of its own. A browser supplies the import `env.rg_request(number, what, id, a: f64, b: f64, ptr, len)`. An iOS or Android host registers a function of the same shape with `rusty_gui::platform::portable::set_requests`. `rg_connect` does it from C. Without one, files use the dialogs of the system or say that they are not available. Copy the `len` bytes at `ptr` during the call, never answer inside it, and answer once with event 30.

| Number | What | Answer |
| --- | --- | --- |
| 1 | Choose files. `a` = 1 for several, data = accepted extensions such as `.png,.jpg` | `[{"file":number,"name":…,"size":bytes,"type":…}]`, empty when the person gave up. A phone may add `"path"`, a copy of its own that `PickedFile::path` gives |
| 2 | Read `b` bytes from byte `a` of file `id` | The bytes |
| 3 | Nobody needs file `id` any more | None |
| 4 | Begin saving `a` bytes (negative when unknown) under the name in the data. `b` = 1: the person says where | The number of the destination in digits, empty when the person gave up |
| 5 | Write the data at byte `a` of destination `id` | Empty |
| 6 | Destination `id` is complete. `b` = 0: give it to the person, 1: keep it as a file. Data = media type | For 1 the file, as for 1 above |
| 7 | Throw destination `id` away | None |
| 8 | Wait `a` milliseconds | Empty |
| 9 | Open a film or sound as player `id`: file `a`, or the address in the data when `a` is 0 | Empty when it is ready to play |
| 10 | The film `id` has the title in the data, for the lock screen | None |
| 11 | A tap for the finger: `id` 0 one step, 1 picked up, 2 done, 3 needs a look, 4 failed | None |
| 12 | Open the address in the data outside the app | None |
| 13 | A film takes the whole screen: `id` 1 a wide one, 2 another, 0 when it is over. Send event 35 with a = 3 when the person leaves it in another way | None |

`env.rg_media(id, what, value: f64) -> f64` drives a player, on a phone through the second function of `rg_connect`. It answers at once and never calls back; a change by itself, such as the end of a film, is a runtime wake (28).

| Number | Meaning |
| --- | --- |
| 1, 2 | Play, pause |
| 3, 4, 5 | Go to `value` seconds, volume 0–1, speed |
| 6 | Close it and give the decoder back |
| 10 | State: ready 1 + running 2 + waiting 4 + at the end 8 + failed 16 |
| 11, 12 | Seconds played, length in seconds or -1 |
| 13, 14 | Width and height of the picture |
| 15 | A number that changes with each new picture |
