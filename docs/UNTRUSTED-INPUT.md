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
| `platform::single_instance` | An owner-only socket, or a loopback port with a token |

## Adding a capability that a website or device can reach

1. **Give it a name in the host's typed list of capabilities, denied by default.** The transport must look the name up and check the member, the device and the scope before the request reaches a widget or plugin. A handler that checks for itself will eventually be copied without its check.
2. **Accept a typed request, not a string to interpret.** Decode into a struct with bounded fields and reject unknown ones. Never build a shell command from it: `PtyCommand` and `process` take separate arguments.
3. **Separate looking from acting.** Viewing a terminal is one capability and typing into it is another. `synth`, `PtyCommand` and `keystore` are never implied by a viewing permission.
4. **Bound it per connection.** Use a bounded queue so that a fast peer slows itself down, and rate-limit actions.
5. **Send only what that viewer may see.** Leave local paths, environment variables and errors with internal detail out of replies.
6. **Record sensitive actions** with the member, the device and the outcome, without the content.
7. **Test the refusals.** No session, wrong member, wrong device, expired membership, missing scope, oversized and malformed input must each be refused before any effect.

If the engine itself needs a new listener, process launch or link rule, `tests/untrusted_surfaces.rs` fails until you add the file to its list with the reason it is safe. That failure is the prompt for a security review.
