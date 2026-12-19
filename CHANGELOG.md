# Changelog

## Unreleased

- `SumTree` keeps every node at least half full, resumes forward seeks from the cursor, and reports cursor positions in `O(1)`.
- `Rope::slice` shares chunks, and edits merge undersized chunks.
- `TextBuffer` stores its text in a `Rope`. `slice` and `line` return `Cow<str>`, and `as_str()` is a lazily cached contiguous view. Editing 5 MB documents is `O(log n)` per edit.
- `LineLayoutCache` memoizes shaped text across frames with two-generation eviction.
- Characters missing from the built-in faces fall back to system fonts (CoreText cascade, scanned Linux font folders, Segoe faces on Windows).

## 0.1.0 — Initial open-source release

- Build native desktop interfaces on macOS, Linux and Windows with Rust 1.85 and no third-party crates.
- Compose stateful widgets or use a message-driven application with tasks and subscriptions.
- Style controls, charts, text editors and overlays with OKLCH themes, keyboard focus and reduced motion.
- Render through the CPU backend or Metal on macOS. Export headless PNGs and check layout and contrast with geometry probes.
- Explore the examples for animation, Markdown, terminal emulation and desktop integration.
