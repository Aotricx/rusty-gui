# Changelog

## Unreleased

- Font families: `font::installed_families`, `find_family`, `scan_font_dirs` and `system_font_dirs` enumerate TrueType faces from the macOS, Linux (including fontconfig `<dir>` folders) and Windows font folders by reading only the `name`, `OS/2`, `head` and `post` tables. `font::set_family(FontRole::Ui | Mono, Some(name))` (or `set_family_from`, `apply_settings(&FontSettings)`) switches the interface or monospace family at runtime, choosing regular, bold and italic faces and falling back per glyph to the built-in defaults; `None` restores the exact default metrics. `font::generation` changes on every selection, `FontWeight::Bold`, `FontStyle`, `with_text_style`, `shape_run_styled`, `measure_text_styled` and `Canvas::draw_text_styled` add weight and slant control, and `Terminal` and `CodeBlock` now use the monospace role. Nothing is bundled and headless measurement is unchanged until a family is selected.
- Window chrome: `WindowChrome` (custom title bar height, `ControlsSide`, `ControlsStyle`, title bar colour, title visibility) on `WindowConfig::with_chrome`, and runtime `WindowHandle::set_title`, `set_chrome` and `request_control` (`WindowControl::Close | Minimize | ToggleMaximize`). macOS uses a full-size content view, transparent or tinted title bar and repositioned traffic lights; Windows and X11 use a frameless window with edge resizing and caption dragging. The new `TitleBar` widget draws the title and window controls. `WindowCommand::SetChrome` and `WindowAction::SetChrome` cover command-driven hosts.
- Frame readback: `WindowHandle::set_frame_capture`, `last_frame`, `last_frame_shared` and `read_pixel` return the last presented frame (macOS, X11, Win32 and headless), `Canvas::read_pixel`, `Pixmap::read_logical`, and `HeadlessHost::last_frame` / `read_pixel`.
- `PickList` is a layer-aware dropdown: type-ahead (open and closed, expiring through a demand-driven tick), `with_placeholder`, `set_options`, `take_changed` and `active_index`. `Scrollable` lets an open dropdown paint above its scrollbars and outside its viewport, receive pointer input there, and dismiss on outside presses without hitting scrolled-away content.
- `platform` desktop services, all std-only: `process` (`kill_process_group`, interruptible `ExitWatch` over pidfd/kqueue/job objects), `tray` (`Tray::spawn`, `set_unread`, menu, click events; NSStatusItem, StatusNotifierItem + dbusmenu, `Shell_NotifyIcon`; unread badge dot composited with a transparent ring), `notify` (`Notifier`; freedesktop with `ActionInvoked`, macOS `osascript`, Windows balloon; bounded in-flight tracking), `keystore` (`KeyStore`; Keychain, Credential Manager, Secret Service, AES-256-GCM file fallback, env override), `single_instance` (second launch forwards `show` + argv), `safe_open` (open only if the extension cannot run code, else reveal; Mark-of-the-Web), an in-crate `dbus` client, and `events` (`EventSink`, `window_sink`, `ServiceEvent`) for delivery as `Event::User`. See `examples/desktop_services.rs`.
- `WindowHandle` / `Waker`: wake the native event loop, request a redraw and deliver `Event::Wake` / `Event::User` from any thread (AppKit main queue, X11 self-pipe, Win32 `PostMessageW`, headless recording). Install through `WindowConfig::with_handle` or `with_waker_installer`.
- Non-blocking file dialogs (`pick_file_async`, `pick_files_async`, `pick_folder_async`, `save_file_async`, `*_channel`) delivered as `Event::FileDialog`; Linux (`zenity`/`kdialog`) and Windows (comdlg32/shell32) blocking dialogs.
- `Widget::wants_tick`: animations discovered during layout arm frames in every host without another event; forwarded by containers and wrappers.
- Canvas performance: reduced-resolution blur, parallel layer composition, pixel-aligned layer blits and division-free opaque blending; a release-mode timing test guards full 2x windows.
- `Clipboard::read_image` / `write_image` (PNG bytes) for macOS and the memory clipboard.
- Pointer events carry a millisecond timestamp and `PointerKind` (`Event::pointer_info`, `PointerInfo`, `HeadlessHost::dispatch_pointer`).
- Public `StyleRun`, `TextLayout::styled`, `selection_on_lines`, `x_for_byte`, `line_index_for_position`.
- `RichText::set_selection`, `with_selection`, `Highlight` / `HighlightKind`, `plain_text`, `text_layout`; public `Tone::color`.
- Canvas: pixmap blits with opacity, rotation and affine transforms, offscreen layers, `Pixmap::canvas_at`, backdrop blur and frosted surfaces, dashed rounded outlines, wrapped aligned text.
- Offscreen rendering of widgets (`render_widget`) for drag previews and fades.
- Icons: Link, Diagram, Branch, Star, Reply, Code, Maximize, Minimize and status marks.
- `TextEditor` frameless mode and `set_placeholder`, `RichText` font size and scale, public `CodeBlock::height`.
- `Router` for container event, focus and hover routing.
- `civil`: TZif parsing, local UTC offset and date formatting.
- Add `rusty_gui::crypto`: SHA-2, HMAC, HKDF, AES-256-GCM, P-256 (ECDSA with RFC 6979, ECDH, SPKI/raw/JWK), Ed25519 verification, base64url, DEFLATE/gzip/zlib and OS randomness, with no dependencies.
- `platform::power::KeepAwake`: RAII keep-awake (IOPMAssertion on macOS, a logind inhibitor lock held through `systemd-inhibit` on Linux, `SetThreadExecutionState` on a dedicated thread on Windows), released on drop.
- `platform::idle::idle_time` / `idle_seconds`: system-wide user idle time (IOHIDSystem `HIDIdleTime`; X11 MIT-SCREEN-SAVER or the Mutter / KDE session-bus idle monitors on Linux; `GetLastInputInfo` on Windows).
- `platform::metrics::Sampler`: CPU per core and total, memory and swap, disks and disk IO, network throughput, battery, temperatures, fans, GPU utilisation, thermal state and per-process CPU and memory by pid, with absent readings reported as `None` plus a reason in `Machine::unavailable`.
- `platform::permissions`: privacy status, request and System Settings deep links for Screen Recording, Accessibility, Microphone, per-app Automation and Full Disk Access (macOS; the Windows microphone consent switch; "not applicable" elsewhere).
- `crypto`: `Sha1`, `sha1`, `hmac_sha1`, RFC 4226 `hotp`, RFC 6238 `totp`, `TotpSecret` (base32 and `otpauth://` parsing), `base32_encode` / `base32_decode`, and X25519 (`X25519SecretKey`, `X25519PublicKey`, RFC 7748, SPKI and PKCS#8 DER) for the vault's device key wrap.
- `net::tls::upgrade` (STARTTLS): upgrades an already connected, already used `TcpStream` to TLS with the same chain and host verification as `connect`, for IMAP and SMTP. OpenSSL uses `SSL_set_fd`, SChannel drives the handshake over the socket, and macOS (Network.framework cannot adopt a descriptor) carries the socket through a one-shot loopback relay with the server name and trust checked against the real host.

## 0.1.0 — Initial open-source release

- Build native desktop interfaces on macOS, Linux and Windows with Rust 1.85 and no third-party crates.
- Compose stateful widgets or use a message-driven application with tasks and subscriptions.
- Style controls, charts, text editors and overlays with OKLCH themes, keyboard focus and reduced motion.
- Render through the CPU backend or Metal on macOS. Export headless PNGs and check layout and contrast with geometry probes.
- Explore the examples for animation, Markdown, terminal emulation and desktop integration.
