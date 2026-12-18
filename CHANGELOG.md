# Changelog

## Unreleased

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
