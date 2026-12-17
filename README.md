# rusty-gui

**A calm, accessible, zero-dependency UI library written in pure Rust — built for both humans and AI coding agents.**

[![Zero Dependencies](https://img.shields.io/badge/dependencies-0-2bb3a8.svg)](Cargo.toml)
[![Rust 1.85+](https://img.shields.io/badge/rust-1.85%2B-orange.svg)](Cargo.toml)
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE-MIT)
[![CI](https://github.com/Aotricx/rusty-gui/actions/workflows/ci.yml/badge.svg)](.github/workflows/ci.yml)

`rusty-gui` builds an entire desktop UI stack from scratch on Rust `std` and thin OS FFI — zero third-party crates in `[dependencies]`, `[dev-dependencies]`, or `[build-dependencies]`. Everything from perceptual OKLCH theme generation, calm bounce-free animations, and TrueType rasterization to Metal GPU rendering, Markdown syntax highlighting, a VT100 terminal emulator, and automated geometry/contrast probing lives in one cohesive, fast-compiling crate.

<p align="center">
  <img src="docs/assets/demos/dashboard.gif" alt="rusty-gui System Monitor Dashboard" width="100%">
</p>

---

## Interactive Demo Gallery

These 16 demos use [the examples](examples/) and deterministic input recorded through `HeadlessHost` at 20 fps.

<table>
  <tr>
    <td width="50%"><img src="docs/assets/demos/animations.gif" alt="Motion Studio — Spring, Keyframes, Fade, Slide, Collapse, Crossfade"></td>
    <td width="50%"><img src="docs/assets/demos/gallery-themes.gif" alt="Live OKLCH Theme Selector & HSB Color Picker"></td>
  </tr>
  <tr>
    <td align="center"><b>Motion Studio</b> — <code>cargo run --release --example animations</code><br><sub>Bounce-free <code>Spring</code>, <code>AnimationTimeline</code>, <code>Fade</code>, <code>Slide</code>, <code>Collapse</code> &amp; <code>Crossfade</code></sub></td>
    <td align="center"><b>OKLCH Theme Selector</b> — <code>cargo run --release --example gallery</code><br><sub>11 perceptual OKLCH presets, live HSB <code>ColorPicker</code>, Dark/Light &amp; 12-step palettes</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/gallery-controls.gif" alt="Core Controls, Switch Glide, Sliding Tabs & TextBox"></td>
    <td><img src="docs/assets/demos/gallery-overlays.gif" alt="Animated Dialog, Sheet, MenuButton & PromptCard"></td>
  </tr>
  <tr>
    <td align="center"><b>Core Controls</b> — <code>cargo run --release --example gallery -- --section controls</code><br><sub>Animated <code>Switch</code> glide, sliding <code>Tabs</code> &amp; <code>SegmentedControl</code>, blinking caret &amp; <code>DocumentTabs</code></sub></td>
    <td align="center"><b>Animated Overlays</b> — <code>cargo run --release --example gallery -- --section overlays</code><br><sub><code>Dialog</code> scrim + lift, edge-sliding <code>Sheet</code>, <code>MenuButton</code> &amp; <code>PromptCard</code></sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/composable-workspace.gif" alt="100k VirtualList, PaneGrid, ComboBox, Popover & VerticalSlider"></td>
    <td><img src="docs/assets/demos/desktop-features.gif" alt="MenuBar, ContextMenu, DragList, DropZone & Color Emoji"></td>
  </tr>
  <tr>
    <td align="center"><b>Composable Workspace</b> — <code>cargo run --release --example composable_workspace</code><br><sub>100k-row <code>VirtualList</code>, resizable <code>PaneGrid</code>, <code>ComboBox</code>, <code>Popover</code> &amp; <code>VerticalSlider</code></sub></td>
    <td align="center"><b>Desktop Features</b> — <code>cargo run --release --example desktop_features</code><br><sub><code>MenuBar</code>, <code>ContextMenu</code>, reorderable <code>DragList</code>, <code>DropZone</code> &amp; CoreText color emoji</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/markdown.gif" alt="Pure-Rust MarkdownView & 9-Language CodeBlock"></td>
    <td><img src="docs/assets/demos/terminal.gif" alt="Pure-Rust VT100 Terminal & POSIX PTY"></td>
  </tr>
  <tr>
    <td align="center"><b>Markdown &amp; CodeBlock</b> — <code>cargo run --release --example markdown</code><br><sub>CommonMark/GFM, interactive task lists, 9-language highlighting &amp; one-click Copy</sub></td>
    <td align="center"><b>VT100 Terminal &amp; PTY</b> — <code>cargo run --release --example terminal</code><br><sub>Streaming ANSI/256/TrueColor emulator, 2,000-line scrollback, selection &amp; POSIX PTY</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/image.gif" alt="Pure-Rust PNG/BMP/PPM Decoders, ContentFit & QrCode"></td>
    <td><img src="docs/assets/demos/reactive.gif" alt="Elm-Style ApplicationHost, Tasks & Transitions"></td>
  </tr>
  <tr>
    <td align="center"><b>Image &amp; QR Code</b> — <code>cargo run --release --example image</code><br><sub>Pure-Rust PNG/BMP/PPM codecs, all 5 <code>ContentFit</code> modes &amp; Reed-Solomon <code>QrCode</code></sub></td>
    <td align="center"><b>Reactive Application</b> — <code>cargo run --release --example reactive</code><br><sub>Elm-style <code>Application</code> + <code>ApplicationHost</code>, async <code>Task</code>s &amp; smooth <code>Transition</code>s</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/canvas.gif" alt="Retained 2D VectorCanvas with Paths, Curves & Hover"></td>
    <td><img src="docs/assets/demos/rich-text.gif" alt="Selectable Multi-Span RichText, Code Pills & Links"></td>
  </tr>
  <tr>
    <td align="center"><b>2D Vector Canvas</b> — <code>cargo run --release --example canvas</code><br><sub>Retained <code>VectorCanvas</code> with cubic Béziers, fills, strokes &amp; hit-tested series</sub></td>
    <td align="center"><b>Text &amp; RichText</b> — <code>cargo run --release --example rich_text</code><br><sub>Multi-span <code>RichText</code>, drag selection, inline code pills &amp; keyboard-accessible links</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/native-input.gif" alt="Live Option Keys, CJK IME Preedit/Commit & Focus Routing"></td>
    <td><img src="docs/assets/demos/scene.gif" alt="Owned Scene, Z-Layering, Clips & Elevation Shadows"></td>
  </tr>
  <tr>
    <td align="center"><b>Native Input &amp; IME</b> — <code>cargo run --release --example native_input</code><br><sub>Option-key composition, CJK IME preedit/commit, <code>KeyUp</code> &amp; native cursors</sub></td>
    <td align="center"><b>Scene &amp; Tiled Renderer</b> — <code>cargo run --release --example scene</code><br><sub>Z-layering, nested clips, composed transforms, elevation shadows &amp; damage tracking</sub></td>
  </tr>
  <tr>
    <td colspan="2" align="center">
      <img src="docs/assets/demos/hello.gif" alt="Hello Starter App with Blinking Caret & Theme Toggle" width="62%"><br>
      <b>Hello Starter</b> — <code>cargo run --release --example hello</code><br>
      <sub>Minimal commented starter app with <code>TextBox</code> blinking caret, <code>Button</code>, <code>Badge</code> &amp; Dark/Light toggle</sub>
    </td>
  </tr>
</table>

---

## Why `rusty-gui`?

- **Rule 0 — Strictly Zero Third-Party Dependencies:** Enforced automatically by [`tests/zero_deps.rs`](tests/zero_deps.rs) on every `cargo test` run. No 300-crate dependency graphs, no supply-chain surprises, fast clean builds.
- **Built for AI-Driven UI Development:** Shipping with [`AGENTS.md`](AGENTS.md), [`docs/AI-GUIDE.md`](docs/AI-GUIDE.md), [`llms.txt`](llms.txt), deterministic headless 2× PNG rendering (`HeadlessHost`), and automated layout/contrast verification (`probe::audit_tree`) so AI agents can write, test, render, and visually verify studio-grade Rust UIs in a closed loop.
- **Perceptual OKLCH Design System:** Generates 12-step neutral & accent scales plus 8-color categorical data palettes in OKLCH space with binary-search sRGB gamut mapping and verified WCAG 2.2 AA contrast (`>= 4.5:1` text, `>= 3.0:1` UI/focus).
- **Calm, Bounce-Free Motion & Native UX:** True `:focus-visible` discipline (mouse clicks stay clean and ring-free; keyboard `Tab` shows crisp focus rings), concentric nested corner radii (`CornerRadii::inner`), 4px spacing rhythm, 24px desktop / 44px touch targets, 530ms blinking text carets, and demand-driven 120–240ms animations (`Spring`, `AnimationTimeline`, `Fade`/`Slide`/`Collapse`/`Crossfade`, smooth overlays & scrolling) respecting `motion.reduced` with zero idle polling.
- **Full Desktop Engine Included:**
  - Pure-Rust `.ttf`/`.ttc` TrueType parser & analytical scanline rasterizer (+ macOS CoreText color emoji & CJK fallback)
  - 64×64 tiled dirty-region CPU renderer **and** zero-dep macOS Metal GPU backend
  - Pure-Rust PNG/BMP/PPM codecs, Reed-Solomon QR code encoder, retained 2D vector canvas
  - Pure-`std` async `Task`/`Subscription`/`RuntimeDriver` with deterministic `FakeClock` testing
  - Pure-`std` RFC 8259 JSON, HTTP/1.1, RFC 6455 WebSocket, and Unix socket JSON-RPC IPC

---

## Quick Start

Requires **Rust 1.85+** and a linker for your target platform.

```sh
git clone https://github.com/Aotricx/rusty-gui.git
cd rusty-gui

# Launch the interactive 5-section component gallery with live theme switching
cargo run --release --example gallery

# Explore the Motion Studio, beginner starter app, or System Monitor dashboard
cargo run --release --example animations
cargo run --release --example hello
cargo run --release --example dashboard

# Run formatting, strict lints, and the full test suite
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo test --example animations
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
```

### Headless 2× PNG Snapshots & Demo GIFs (No Display Required)

Every example supports headless 2× Retina rendering with automated geometry & contrast probing:

```sh
cargo run --example dashboard -- --snapshot .private/evidence/dashboard-dark.png
cargo run --example dashboard -- --snapshot .private/evidence/dashboard-light.png --light
```

To regenerate all 16 interactive demo GIFs locally (requires macOS + `ffmpeg`):

```sh
./scripts/record-demos.sh
```

---

## Built for AI-Assisted UI Creation

Want Claude, Codex/GPT, Gemini, or Cursor to build crisp, bug-free Rust UIs with `rusty-gui`? Point your agent directly at:

1. **[`docs/AI-GUIDE.md`](docs/AI-GUIDE.md)** — Complete 65+ widget & animation picker table, design token cheatsheet, copy-paste app recipes, anti-patterns, and a 4-step self-verification loop.
2. **[`AGENTS.md`](AGENTS.md)** — Engineering rules, Rule 0, MSRV 1.85, `:focus-visible`, and mandatory TDD + `probe::audit_tree` + visual inspection workflow.
3. **[`llms.txt`](llms.txt)** — Standard machine-readable repository map for LLM coding tools.
4. **[`docs/UI-DESIGN.md`](docs/UI-DESIGN.md)** & **[`docs/UI-CHECKLIST.md`](docs/UI-CHECKLIST.md)** — Token specs and automated/visual acceptance criteria.

Because `rusty-gui` includes `HeadlessHost` and `probe::audit_tree`, an AI agent can verify zero overlaps, valid 24px/44px hit targets, concentric padding, WCAG AA contrast across Dark/Light × Desktop/Compact, and visually inspect 2× PNGs right inside its test loop — without needing a live display server.

---

## Examples

| Example | Command | Highlights |
|---|---|---|
| **Motion Studio** | `cargo run --release --example animations` | Bounce-free `Spring`, `Keyframe`/`AnimationTimeline`, `Fade`, `Slide`, `Collapse`, `Crossfade`, `Transition`, reduced-motion toggle |
| **System Monitor** | `cargo run --release --example dashboard` | Realistic multi-panel dashboard: KPIs, `Sparkline`, `Meter`, `RingGauge`, `ActivityRail`, `MarkdownView` |
| **Full Gallery** | `cargo run --release --example gallery` | 5-section interactive gallery with live OKLCH `ThemeSelector`, HSB `ColorPicker`, animated controls & overlays |
| **Hello Starter** | `cargo run --release --example hello` | Minimal, commented greeting card with `TextBox`, `Button`, `Badge`, Dark/Light toggle |
| **Composable Workspace** | `cargo run --release --example composable_workspace` | 100k-row `VirtualList`, resizable `PaneGrid`, `Scrollable`, `ComboBox`, `Popover`, `Themer`, `VerticalSlider` |
| **Desktop Features** | `cargo run --release --example desktop_features` | `MenuBar`, `ContextMenu`, reorderable `DragList`, OS `DropZone`, macOS CoreText color emoji |
| **Markdown & Code** | `cargo run --release --example markdown` | CommonMark/GFM parser, 9-language syntax-highlighted `CodeBlock` with Copy, tables, task lists |
| **Terminal Emulator** | `cargo run --release --example terminal` | VT100/ANSI/TrueColor `Terminal` widget + POSIX PTY shell integration |
| **Image & QR** | `cargo run --release --example image` | Pure-Rust PNG/BMP/PPM decoders, all 5 `ContentFit` modes, scannable `QrCode` |
| **Reactive App** | `cargo run --release --example reactive` | Elm-style `Application` + `ApplicationHost` + `Transition` + async `Task` |
| **2D Vector Canvas** | `cargo run --release --example canvas` | Retained `VectorCanvas` with paths, cubic Béziers, fills, strokes, transforms |
| **Text & RichText** | `cargo run --release --example rich_text` | Selectable multi-span `RichText`, inline code pills, keyboard/pointer links |
| **Native Input & IME** | `cargo run --release --example native_input` | Live AppKit Option keys, IME preedit/commit, `KeyUp`, focus, and native cursors |
| **Scene & Renderer** | `cargo run --release --example scene` | Z-layering, nested clips, transforms, elevation shadows, and shared `Arc<ImageData>` |

---

## Widget & Subsystem Catalog

- **Inputs & Pickers:** `Button`, `IconButton`, `TextBox`, `TextEditor`, `SearchField`, `ComboBox`, `PickList`, `DatePicker`, `Checkbox`, `Radio`, `Switch`, `Slider`, `VerticalSlider`, `ColorPicker`, `ThemeSelector`
- **Navigation & Workspace:** `Tabs`, `DocumentTabs`, `SegmentedControl`, `MenuBar`, `ContextMenu`, `MenuButton`, `Scrollable`, `VirtualList` (100k+ rows), `DragList`, `DropZone`, `PaneGrid`, `SplitView`, `Row`, `Column`, `Container`, `Stack`, `Grid`, `Responsive`, `Rule`, `Space`, `Themer`, `MouseArea`, `Hover`, `Opaque`, `Sensor`, `Lazy`, `Component`
- **Motion & Animation:** `Spring` (analytical critically damped), `Keyframe`, `AnimationTimeline`, `stagger_delay`, `Interpolate` (`f32`, `Point`, `Color`, `Size`, `Rect`, `CornerRadii`), `Animated`, `Easing`, `Pace`, `SpringlessTransition`, `Fade`, `Slide` (`SlideDirection`), `Collapse`, `Crossfade`, `Transition`, smooth `Dialog`/`Sheet`/`PromptCard` (`open_animated`), smooth `Scrollable`/`VirtualList` scrolling
- **Content & Media:** `Text`, `RichText`, `MarkdownView`, `CodeBlock`, `Terminal`, `Card`, `Tile`, `TileStrip`, `List`, `Table`, `Badge`, `Dot`, `Chip`, `Notice`, `EmptyState`, `Avatar`, `PageHeader`, `SectionTitle`, `Eyebrow`, `Toolbar`, `Details`, `Image` (PNG/BMP/PPM), `QrCode`, `VectorCanvas`, `Icon`
- **Data Viz & Agent Activity:** `Sparkline`, `StatTile`, `Bars`, `Meter`, `ProgressBar`, `RingGauge`, `DualRing`, `ProgressRing`, `Heatmap`, `UptimeStrip`, `Timeline`, `Skeleton`, `SkeletonText`, `StatusDot`, `StatusPill`, `ActivityRail`, `AgentCard`
- **Overlays & Native OS:** `Dialog` (with dirty guard), `Sheet`, `Overlay`, `PromptCard`, `Popover`, `Tooltip`, `FileDialog`, `NativeMenuBar`, `TrayMenuConfig`, `AccessibilityTree`
- **Pure-`std` Core Subsystems:** `color` (OKLCH), `theme` & `theme_presets`, `animation`, `font` & `ttf`, `paint` & `scene` & `renderer`, `graphics`, `image` & `png`, `layout_engine`, `text` & `clipboard`, `input` & `overlay`, `tree` & `runtime` (async executor + `FakeClock`), `markdown`, `terminal` (VT100 + POSIX PTY), `ipc` (JSON, HTTP/1.1, WebSocket RFC 6455, Unix JSON-RPC), `probe`

---

## Platform Support

| Platform | Windowing & Graphics | Status |
|---|---|---|
| **macOS** | Pure `extern "C"` AppKit, Metal GPU (with CPU fallback), CoreText emoji/CJK, `NSTextInputClient` IME, `NSMenu`/`NSOpenPanel`/`NSDraggingDestination`, Accessibility bridge | Native tests include offscreen Metal rendering |
| **Linux** | Runtime `dlopen("libX11.so.6")` X11 windowing + headless CPU/PNG + POSIX PTY (compiles without `libx11-dev` installed) | Headless tests in CI. Live X11 testing welcome |
| **Windows** | Pure `extern "system"` Win32 (`user32` / `gdi32` / `shell32`) GDI windowing + `WM_DROPFILES` | Win32 input tests in CI. Live window testing welcome |
| **Headless (All OS)** | `HeadlessHost` 64×64 tiled CPU renderer, PNG export, `probe::audit_tree` | Runs without a display server |

---

## Documentation

- [docs/AI-GUIDE.md](docs/AI-GUIDE.md) — AI Builder's Handbook & Widget Picker
- [AGENTS.md](AGENTS.md) — Contributor & AI Agent Engineering Rules
- [docs/UI-DESIGN.md](docs/UI-DESIGN.md) — OKLCH Color System, Surfaces, Geometry, Motion & `:focus-visible`
- [docs/UI-CHECKLIST.md](docs/UI-CHECKLIST.md) — Verification Checklist
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — Original architecture proposal and roadmap
- [CONTRIBUTING.md](CONTRIBUTING.md) — How to Contribute
- [CHANGELOG.md](CHANGELOG.md) — Release notes

## License

Dual-licensed under either of:

- **MIT License** ([LICENSE-MIT](LICENSE-MIT))
- **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE))

at your option.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
