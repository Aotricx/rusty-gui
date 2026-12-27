# Untrusted input and remote features

An app built with `rusty-gui` can show a person's terminals and chats to a website or another device. The engine draws whatever it is given and reports what a person did, so it is one of two layers of defense:

| Layer | Decides |
| --- | --- |
| The host app | Who is connected, whether they may use this capability, and whether this action is allowed. The engine never authenticates or authorizes anyone. |
| The engine | Whether bytes from outside can crash it, hang it, exhaust memory, disguise what a person is looking at, or come back out as something executable. |

## Rules for every value from outside

Outside means a network peer, a website, terminal output, a pasted or loaded file, Markdown, HTML, SVG, a diagram, an image, a font, or anything a model wrote.

1. **Use [`rusty_gui::untrusted`](../src/untrusted.rs).** It answers whether text reorders what a person reads, whether a link may be offered, which site it leads to, and whether a name is safe as a file name. Do not write another scheme check or bidi filter. `tests/untrusted_surfaces.rs` fails when one appears elsewhere.
2. **Bound everything before allocating.** Cap bytes, counts, nesting and pixels at the parser, and return an error or a visible truncation. A cap that drops content silently is a bug.
3. **Do linear work.** A failed lookahead must not rescan the rest of the input. Test with a megabyte of the worst opening character.
4. **Index text by character boundary.** Test with `é`, `→`, U+3000 and a byte order mark.
5. **Show the whole of anything a person approves.** Wrap or scroll it, pass it through `display_text`, and never let content press, focus or relabel the control that approves it.
6. **Keep secrets out of `Debug`, labels and accessibility names.** Print a length or a redaction.

## What faces outward

| Surface | Protected by |
| --- | --- |
| `net` (HTTPS, SSE, `wss://`) | System TLS with chain and host checks that cannot be switched off, size limits, deadlines, credentials dropped on a cross-origin redirect |
| `ipc` (HTTP, WebSocket, JSON-RPC) | Framing, size, depth and handshake time limits. Plaintext: local use only. A server a browser can reach must accept with `WsConnection::accept_tcp` and an `OriginPolicy`, which refuses unlisted `Origin` and `Host` values. |
| `terminal` | Bounded sequences, clusters, replies and scrollback. Programs cannot read the clipboard, or write it unless `ClipboardAccess` says so. Pasted control characters are removed. Snapshots are validated on restore. |
| `markdown`, `richtext`, `svg`, `diagram`, `image` | Bounded parsers that never fetch, run or open anything |
| `media` | Reads MKV, WebM, AVI, FLV and MP4 without decoding them. Sizes are checked against the file, memory follows the number of packets, and nothing named inside is opened. The copy it writes still goes to the system's decoders, which are not ours |
| `media::Player` | A film goes to the player of the system or the browser, which is not ours, from a file or an address your app gives. Check an address that somebody else wrote before you open it |
| `files` | Names of chosen, dropped and saved files pass `safe_file_name`. A part is never larger than asked for, and an unfinished file never stands under its final name |
| `pdf` | Bounded parsers in Rust. No script, form action, attached file or outside address in a document is ever run, opened or fetched. A link is told to the app. Passwords stay out of `Debug` |
| `platform::pictures` | WebP and AVIF go to the system's decoder (ImageIO, WIC, libwebp), which is not ours: opt-in, only these two formats, and the pixel size in the header is checked first |
| Input methods on Linux | IBus and Fcitx run as the same person and see every key, as in any other program. Password fields leave them out. One that hangs is dropped after three seconds, and its keys are typed plainly. |
| `widgets` | Links and file requests are reported to the host, never followed. An assistive or automated press reaches the named control or nothing. |
| `web`, `mobile` hosts | Text and attributes only, never markup. Input is validated by length and kind. See the page policy in [PORTABLE.md](PORTABLE.md). |
| `platform::synth`, `platform::capture` | Desktop control and screenshots with bounded input and the system's own consent. **No authorization of their own.** |
| `platform::safe_open` | Reveals a file that could run instead of opening it |
| `platform::opened` | Links any web page can send to a Mac app. Control characters and more than 64 KiB never arrive. What a link may do is up to the app: show something, and ask before anything else |
| `platform::single_instance` | An owner-only socket, or a loopback port with a token |
| `platform::web --serve` | A developer's preview: loopback only, reads the built page and nothing else |

## Damaged input

A damaged file or a strange server gives an error, or a picture with a hole. It never gives a panic, a hang, endless memory or a wrong memory access. This is every reader of outside data, and who writes that data in an app that uses the library:

| Reader | Who feeds it |
| --- | --- |
| PNG, JPEG, GIF, BMP, PPM (`png`, `image`) | A picture in a message, an avatar, a file that is dropped or pasted, a picture in terminal output |
| MKV, WebM, AVI, FLV, MP4 and VP8 frames (`media`) | A film in a message or a chosen file |
| Captions (`media`) | A file beside a film |
| PDF with its packed streams (`pdf`) | An attachment |
| Fonts (`ttf`, `cff`, `shaping`, `color_font`) | A document that brings its own, a font the person installed |
| Deflate, gzip, zip and other packed data | Inside pictures, documents and downloads |
| JSON, HTTP, event streams, WebSocket (`net`, `ipc`) | Any server, a program on the same computer |
| Markdown, HTML, rich text, SVG, diagrams, source code, patches | A message, a model, a pasted text, a file of a repository |
| Terminal output and restored screens (`terminal`) | Every program that runs in it, and a remote computer |
| Links, encoded text, the text of a QR code, dates, keystrokes | A message, a website, a settings file |
| Lists of files (clipboard, drag and drop) | Any other program of the person |
| Messages on the desktop bus | Any other program of the person |

`tests/broken_input.rs` tries each of them, and `src/broken_input.rs` those that are not public. They start from valid samples, then cut them short, flip bits, put lengths and counts at their limits and nest deeply. A short round runs in every check. The seed is fixed and printed, and a fault is reported with the smallest input that still causes it.

For a longer search, for example after changing a parser, run it with overflow checks and a memory limit:

```sh
export CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true CARGO_PROFILE_RELEASE_OVERFLOW_CHECKS=true
export RUSTY_GUI_BROKEN_SECONDS=60 RUSTY_GUI_BROKEN_SEED=7
ulimit -v 8000000
cargo test --release --test broken_input -- --test-threads=2
cargo test --release --lib -- --test-threads=2 broken_input a_damaged_film
```

`RUSTY_GUI_BROKEN_KEEP=<folder>` writes each input there before it is read, which names one that ends the whole process, and `RUSTY_GUI_BROKEN_FONTS=<file>:<file>` adds whole fonts. A new reader gets a sample there. A fault becomes a test of its own beside the other tests of that reader, with the smallest input.

## Adding a capability that a website or device can reach

1. **Give it a name in the host's typed list of capabilities, denied by default.** The transport must look the name up and check the member, the device and the scope before the request reaches a widget or plugin. A handler that checks for itself will eventually be copied without its check.
2. **Accept a typed request, not a string to interpret.** Decode into a struct with bounded fields and reject unknown ones. Never build a shell command from it: `PtyCommand` and `process` take separate arguments.
3. **Separate looking from acting.** Viewing a terminal is one capability and typing into it is another. `synth`, `PtyCommand` and `keystore` are never implied by a viewing permission.
4. **Bound it per connection.** Use a bounded queue so that a fast peer slows itself down, and rate-limit actions.
5. **Send only what that viewer may see.** Leave local paths, environment variables and errors with internal detail out of replies.
6. **Record sensitive actions** with the member, the device and the outcome, without the content.
7. **Test the refusals.** No session, wrong member, wrong device, expired membership, missing scope, oversized and malformed input must each be refused before any effect.

If the engine itself needs a new listener, process launch or link rule, `tests/untrusted_surfaces.rs` fails until you add the file to its list with the reason it is safe. That failure is the prompt for a security review.

## Panels supplied as data

`DataPanel::read` accepts an array of widget descriptions up to 64 KiB. It
builds at most 128 nodes with four levels of groups and 128 items per list.
These bounds keep one description from expanding into an unbounded layout.
An unknown type, missing picture, repeated control ID or malformed part leaves
a visible warning. The reader uses only the supplied map of decoded pictures
and the library's passive inline SVG parser. It has no address resolver.
The host owns the picture map, saved values and action policy. Keep each of
these specific to one panel. Never let an action ID grant access.

Panel code uses the plain display text for highlighting and explicit copying.
The language tag only selects colours. Table headers and cells use the same
text checks, with at most 128 rows and 128 columns and one cell per column in every row.
Badge tones are fixed and progress must be a fraction from zero to one.

Panel links require a web address accepted by `display_host`. The whole address
wraps above the control. A press reports the address separately from button IDs.
The host decides what is allowed and confirms the exact destination in its own
UI before opening anything. Button styling grants no privileges.

Use `reread` only for a new description of the same panel from the same owner.
It carries edits by field ID and kind. Start with `read` for another owner.
Refreshed descriptions go through the same checks as the first one.

The host supplies a map of decoded images or image states. A picture can only
name a key in that map. Pending and failed entries cannot start a request.
Captions are plain display text and zoom uses the same decoded pixels.

A `secret` uses `SecureInput`. It never takes a default from the description
or saved map. Reveal affects paint alone. Neither `values()` nor a change of
field type can export its text. Only a trusted host should call
`consume_secret` for an expected field, after validation. Discard the form
when leaving it. Workplace retains only whether a sample key was provided.
