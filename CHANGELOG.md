# Changelog

## Unreleased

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

## 0.1.0 — Initial open-source release

- Build native desktop interfaces on macOS, Linux and Windows with Rust 1.85 and no third-party crates.
- Compose stateful widgets or use a message-driven application with tasks and subscriptions.
- Style controls, charts, text editors and overlays with OKLCH themes, keyboard focus and reduced motion.
- Render through the CPU backend or Metal on macOS. Export headless PNGs and check layout and contrast with geometry probes.
- Explore the examples for animation, Markdown, terminal emulation and desktop integration.
