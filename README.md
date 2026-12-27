<p align="center">
  <img src="docs/assets/banner.svg" alt="rusty-gui — Zero-dependency pure-Rust desktop UI library" width="100%">
</p>

<p align="center">
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/dependencies-0-2bb3a8?style=for-the-badge" alt="Zero Dependencies"></a>
  <a href="Cargo.toml"><img src="https://img.shields.io/badge/rust-1.85%2B-f08242?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 1.85+"></a>
  <a href="https://github.com/Aotricx/rusty-gui/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Aotricx/rusty-gui/ci.yml?branch=main&style=for-the-badge&label=CI" alt="CI Status"></a>
  <a href="LICENSE-MIT"><img src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-5da0f8?style=for-the-badge" alt="License: MIT OR Apache-2.0"></a>
</p>

<p align="center">
  <a href="https://aotricx.dev/rusty-gui/"><b>Documentation &amp; live demos</b></a> &nbsp;·&nbsp;
  <a href="#interactive-demo-gallery"><b>Demos</b></a> &nbsp;·&nbsp;
  <a href="#engine-architecture"><b>Architecture</b></a> &nbsp;·&nbsp;
  <a href="#design-system"><b>OKLCH Design System</b></a> &nbsp;·&nbsp;
  <a href="#quick-start"><b>Quick Start</b></a> &nbsp;·&nbsp;
  <a href="#built-for-ai-assisted-ui-creation"><b>AI Builder's Guide</b></a> &nbsp;·&nbsp;
  <a href="#widget--subsystem-catalog"><b>Widgets</b></a>
</p>

<br>

`rusty-gui` builds a cross-platform UI stack on **Rust `std` and thin OS FFI** — with **strictly zero third-party crates** in `[dependencies]`, `[dev-dependencies]`, or `[build-dependencies]`. Everything from perceptual OKLCH theme generation, calm bounce-free animations, and pure-Rust TrueType rasterization to Metal GPU rendering, Markdown syntax highlighting, a VT100 terminal emulator, and automated geometry/contrast probing lives in one fast-compiling crate.

<p align="center">
  <img src="docs/assets/demos/dashboard.gif" alt="rusty-gui System Monitor Dashboard" width="100%">
</p>
<p align="center">
  <sub><b>System Monitor Dashboard</b> — <code>cargo run --release --example dashboard</code> — live Sparkline scrub, KPIs, Meter, RingGauge, ActivityRail &amp; instant Dark/Light switching</sub>
</p>

<p align="center">
  <a href="docs/assets/demos/friends.mp4"><img src="docs/assets/demos/friends-loop.webp" alt="The orb drags a slider from dark to light, picks a theme from a dial, and then all twenty new widgets change color together" width="100%"></a>
</p>
<p align="center">
  <sub><b>Twenty new widgets, led by a living orb</b> — <a href="docs/assets/demos/friends.mp4">watch the film with sound</a> (31 s) — every widget in it is the real one, and it was <a href="scripts/film/README.md">drawn by rusty-gui itself</a></sub>
</p>

---

## Browser and native mobile

[Build and embed a web application](docs/PORTABLE.md#mount-an-application) or [export HTML and CSS](docs/SITES.md).
Run `./scripts/web.sh` with the Rust WebAssembly target and Node installed to create the site and interactive gallery in `.private/www`.
The same Rust gallery runs on [iOS](mobile/ios/README.md) and [Android](mobile/android/README.md).

## Interactive Demo Gallery

Every single demo below is recorded live through `HeadlessHost` at 20 fps — zero mocks, zero external crates.

### Motion, Themes & Core UI

<table>
  <tr>
    <td width="50%"><img src="docs/assets/demos/animations.gif" alt="Motion Studio — Spring, Keyframes, Fade, Slide, Collapse, Crossfade"></td>
    <td width="50%"><img src="docs/assets/demos/gallery-themes.gif" alt="Live OKLCH Theme Selector & HSB Color Picker"></td>
  </tr>
  <tr>
    <td align="center"><b>Motion Studio</b><br><code>cargo run --release --example animations</code><br><sub>Bounce-free <code>Spring</code>, <code>AnimationTimeline</code>, <code>Fade</code>, <code>Slide</code>, <code>Collapse</code> &amp; <code>Crossfade</code></sub></td>
    <td align="center"><b>OKLCH Theme Selector</b><br><code>cargo run --release --example gallery</code><br><sub>11 perceptual OKLCH presets, live HSB <code>ColorPicker</code>, Dark/Light &amp; 12-step palettes</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/gallery-controls.gif" alt="Core Controls, Switch Glide, Sliding Tabs & TextBox"></td>
    <td><img src="docs/assets/demos/gallery-overlays.gif" alt="Animated Dialog, Sheet, MenuButton & PromptCard"></td>
  </tr>
  <tr>
    <td align="center"><b>Core Controls</b><br><code>cargo run --release --example gallery -- --section controls</code><br><sub>Animated <code>Switch</code> glide, sliding <code>Tabs</code> &amp; <code>SegmentedControl</code>, blinking caret &amp; <code>DocumentTabs</code></sub></td>
    <td align="center"><b>Animated Overlays</b><br><code>cargo run --release --example gallery -- --section overlays</code><br><sub><code>Dialog</code> scrim + lift, edge-sliding <code>Sheet</code>, <code>MenuButton</code> &amp; <code>PromptCard</code></sub></td>
  </tr>
</table>

### Characters & AI Models

<table>
  <tr>
    <td width="50%"><img src="docs/assets/demos/companion.gif" alt="A character is petted, then thinks, works on a laptop and is happy"></td>
    <td width="50%"><img src="docs/assets/demos/companion-crew.gif" alt="Three characters handing work to each other"></td>
  </tr>
  <tr>
    <td align="center"><b>Companion</b><br><code>cargo run --release --example companions</code><br><sub>Six original species act out ten agent states, follow the pointer and like to be petted</sub></td>
    <td align="center"><b>Companion Crew</b><br><code>cargo run --release --example gallery -- --section characters</code><br><sub><code>CompanionCrew</code>: agents side by side who hand work to each other</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/image-generation.gif" alt="A picture being generated, then its variants"></td>
    <td><img src="docs/assets/demos/handoff-graph.gif" alt="Work moving between agents in a graph"></td>
  </tr>
  <tr>
    <td align="center"><b>Image Generation</b><br><code>cargo run --release --example ai_workbench -- --widget image-generation</code><br><sub>Progress as tiles, then coarse to sharp, then variants to choose from</sub></td>
    <td align="center"><b>Handoff Graph</b><br><code>cargo run --release --example ai_workbench -- --widget handoff-graph</code><br><sub><code>HandoffGraph</code>: who gives work to whom, and what came back</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/computer-steps.gif" alt="Replay of what an agent did on a screen"></td>
    <td><img src="docs/assets/demos/response-compare.gif" alt="Two answers compared with their differences marked"></td>
  </tr>
  <tr>
    <td align="center"><b>Computer Steps</b><br><code>cargo run --release --example ai_workbench -- --widget computer-steps</code><br><sub>Screenshots with the marked click and a strip to play through</sub></td>
    <td align="center"><b>Response Compare</b><br><code>cargo run --release --example ai_workbench -- --widget response-compare</code><br><sub>Up to four answers with their differences, time, cost and a vote</sub></td>
  </tr>
</table>

The guides to [characters and reactions](docs/site/characters.md) and to [widgets for AI models](docs/site/ai-widgets.md) cover all nineteen.

### Desktop Workspace, Markdown & Terminal

<table>
  <tr>
    <td width="50%"><img src="docs/assets/demos/composable-workspace.gif" alt="100k VirtualList, PaneGrid, ComboBox, Popover & VerticalSlider"></td>
    <td width="50%"><img src="docs/assets/demos/desktop-features.gif" alt="MenuBar, ContextMenu, DragList, DropZone & Color Emoji"></td>
  </tr>
  <tr>
    <td align="center"><b>Composable Workspace</b><br><code>cargo run --release --example composable_workspace</code><br><sub>100k-row <code>VirtualList</code>, resizable <code>PaneGrid</code>, <code>ComboBox</code>, <code>Popover</code> &amp; <code>VerticalSlider</code></sub></td>
    <td align="center"><b>Desktop Features</b><br><code>cargo run --release --example desktop_features</code><br><sub><code>MenuBar</code>, <code>ContextMenu</code>, reorderable <code>DragList</code>, <code>DropZone</code> &amp; CoreText color emoji</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/markdown.gif" alt="Pure-Rust MarkdownView & 9-Language CodeBlock"></td>
    <td><img src="docs/assets/demos/terminal.gif" alt="Pure-Rust VT100 Terminal & POSIX PTY"></td>
  </tr>
  <tr>
    <td align="center"><b>Markdown &amp; CodeBlock</b><br><code>cargo run --release --example markdown</code><br><sub>CommonMark/GFM, interactive task lists, 9-language highlighting &amp; one-click Copy</sub></td>
    <td align="center"><b>VT100 Terminal &amp; PTY</b><br><code>cargo run --release --example terminal</code><br><sub>Streaming ANSI/256/TrueColor emulator, 2,000-line scrollback, selection &amp; POSIX PTY</sub></td>
  </tr>
</table>

### Graphics, Media, Reactive & Native Input

<table>
  <tr>
    <td width="50%"><img src="docs/assets/demos/image.gif" alt="Pure-Rust PNG/BMP/PPM Decoders, ContentFit & QrCode"></td>
    <td width="50%"><img src="docs/assets/demos/reactive.gif" alt="Elm-Style ApplicationHost, Tasks & Transitions"></td>
  </tr>
  <tr>
    <td align="center"><b>Image &amp; QR Code</b><br><code>cargo run --release --example image</code><br><sub>Pure-Rust PNG/BMP/PPM codecs, JPEG decoding, all 5 <code>ContentFit</code> modes &amp; Reed-Solomon <code>QrCode</code></sub></td>
    <td align="center"><b>Reactive Application</b><br><code>cargo run --release --example reactive</code><br><sub>Elm-style <code>Application</code> + <code>ApplicationHost</code>, async <code>Task</code>s &amp; smooth <code>Transition</code>s</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/canvas.gif" alt="Retained 2D VectorCanvas with Paths, Curves & Hover"></td>
    <td><img src="docs/assets/demos/rich-text.gif" alt="Selectable Multi-Span RichText, Code Pills & Links"></td>
  </tr>
  <tr>
    <td align="center"><b>2D Vector Canvas</b><br><code>cargo run --release --example canvas</code><br><sub>Retained <code>VectorCanvas</code> with cubic Béziers, fills, strokes &amp; hit-tested series</sub></td>
    <td align="center"><b>Text &amp; RichText</b><br><code>cargo run --release --example rich_text</code><br><sub>Multi-span <code>RichText</code>, drag selection, inline code pills &amp; keyboard-accessible links</sub></td>
  </tr>
  <tr>
    <td><img src="docs/assets/demos/native-input.gif" alt="Live Option Keys, CJK IME Preedit/Commit & Focus Routing"></td>
    <td><img src="docs/assets/demos/scene.gif" alt="Owned Scene, Z-Layering, Clips & Elevation Shadows"></td>
  </tr>
  <tr>
    <td align="center"><b>Native Input &amp; IME</b><br><code>cargo run --release --example native_input</code><br><sub>Option-key composition, CJK IME preedit/commit, <code>KeyUp</code> &amp; native cursors</sub></td>
    <td align="center"><b>Scene &amp; Tiled Renderer</b><br><code>cargo run --release --example scene</code><br><sub>Z-layering, nested clips, composed transforms, elevation shadows &amp; damage tracking</sub></td>
  </tr>
  <tr>
    <td colspan="2" align="center">
      <img src="docs/assets/demos/hello.gif" alt="Hello Starter App with Blinking Caret & Theme Toggle" width="60%"><br>
      <b>Hello Starter</b> — <code>cargo run --release --example hello</code><br>
      <sub>Minimal commented starter app with <code>TextBox</code> blinking caret, <code>Button</code>, <code>Badge</code> &amp; Dark/Light toggle</sub>
    </td>
  </tr>
</table>

---

## Engine Architecture

<p align="center">
  <img src="docs/assets/architecture.svg" alt="rusty-gui Zero-Dependency Engine Pipeline" width="100%">
</p>

- **Rule 0 — Strictly Zero Third-Party Dependencies:** Enforced automatically by [`tests/zero_deps.rs`](tests/zero_deps.rs) on every `cargo test` run. No 300-crate dependency trees, no supply-chain surprises, instant clean builds.
- **Full Pure-`std` Engine Included:**
  - `.ttf`/`.ttc`/`.otf`/`.otc` parser for TrueType and PostScript outlines & analytical scanline rasterizer (+ macOS CoreText color emoji & CJK fallback)
  - 64×64 tiled dirty-region CPU SDF renderer **and** zero-dep macOS Metal GPU backend
  - Pure-Rust PNG/BMP/PPM codecs, JPEG decoding, [streaming GIF playback](examples/gif.rs), Reed-Solomon QR code encoder, retained 2D vector canvas
  - Pure-`std` async `Task`/`Subscription`/`RuntimeDriver` with deterministic `FakeClock` testing
  - Pure-`std` RFC 8259 JSON, HTTP/1.1, RFC 6455 WebSocket, and Unix socket JSON-RPC IPC
  - HTTPS, Server-Sent Events and `wss://` over the operating system's TLS stack (`net`)

---

## Design System

<p align="center">
  <img src="docs/assets/oklch-palette.svg" alt="Perceptual OKLCH Theme Scales and Nested Corner Geometry" width="100%">
</p>

- **Perceptual OKLCH Scales:** Generates 12-step neutral & accent scales plus 8-color categorical data palettes in OKLCH space with binary-search sRGB gamut mapping and verified WCAG 2.2 AA contrast (`>= 4.5:1` text, `>= 3.0:1` UI/focus).
- **Calm, Native UX:** True `:focus-visible` discipline (pointer clicks stay calm and outline-free; keyboard `Tab` draws crisp focus rings), mathematically concentric corner radii (`CornerRadii::inner`), 4px spacing rhythm, 24px desktop / 44px touch targets, 530ms blinking carets, and demand-driven 120–240ms bounce-free motion respecting `motion.reduced`.

---

## Quick Start

Requires **Rust 1.85+** (no system package managers or C toolchains needed).

```sh
cargo new hello && cd hello
cargo add rusty-gui --git https://github.com/Aotricx/rusty-gui
```

```rust,no_run
// src/main.rs
use rusty_gui::prelude::*;

fn main() -> Result<(), String> {
    let name = shared(TextBox::new());
    let greet = shared(Button::new("Say hello"));
    let status = shared(Text::new("Who is there?"));
    let page = Column::new()
        .push(FormRow::new("Your name", name.clone()))
        .push(greet.clone())
        .push(status.clone());
    let screen = WindowRoot::new(page).on_event(move |_, _| {
        if greet.borrow_mut().was_clicked() {
            let words = format!("Hello, {}!", name.borrow().value());
            status.borrow_mut().set_text(words);
        }
    });
    run_window(WindowConfig::desktop("Hello", 600, 320, Theme::default_dark()), screen)
}
```

[Getting started](docs/site/getting-started.md) goes on from here, and [everyday tasks](docs/site/everyday.md) has the steps after it: a list that changes and is kept, shortcuts, your own colors, a table with a filter. The folder [`template`](template/README.md) is a whole project to copy: a list, a form, a dialog, remembered settings, tests and a build for browsers.

To look around in the library itself:

```sh
git clone https://github.com/Aotricx/rusty-gui.git
cd rusty-gui

# Launch the interactive component gallery with live theme switching
cargo run --release --example gallery

# Open a workspace page, optionally using --light, --compact, --circle or --lively
cargo run --release --example gallery -- --section composers --lively
cargo run --release --example gallery -- --section files
cargo run --release --example gallery -- --section calendar
cargo run --release --example gallery -- --section email
cargo run --release --example gallery -- --section runs
cargo run --release --example gallery -- --section characters
cargo run --release --example gallery -- --section workbench
cargo run --release --example agent_runs -- --variant controls --compact

# Explore the Motion Studio, beginner starter app, or System Monitor dashboard
cargo run --release --example animations
cargo run --release --example hello
cargo run --release --example dashboard

# Run formatting, strict lints, rustdoc checks, and the full test suite
cargo fmt --check
cargo clippy --all-targets -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
cargo test
```

### Workspace widgets

The **Themes** page offers Circle for fully rounded single-line controls and three motion settings. Standard keeps the existing transitions. Lively adds pointer feedback and page and menu entrances. Off settles transitions immediately.

| Page | Components and behavior |
| --- | --- |
| Composers | `Composer` combines the editor, choices, chips and action buttons in Workspace, Command and Minimal layouts. Press Shift+Enter for a new line. The plus button stages a sample file. Click its name to preview it or the close icon to remove it. |
| Files | `ArtifactCard` previews images, source, Markdown, plain text and tables. Open toggles the preview height. |
| Calendar | `Calendar` drives a day or week `Agenda`. Select Sample day to see overlapping invitations. `Availability` combines busy intervals and proposes local times. |
| Email | `EmailView` renders decoded plain text or a structural subset of HTML, with links, quoted history and attachments. Images in HTML display alt text. |
| Browser | Explore the expanded Atlas workspace in `FileBrowser`. Select a file and press Space for a preview. Use the arrows to navigate, Escape to return, or Alt+Left and Alt+Right for folder history. On a phone, tap Folders to switch panes. |
| Desktop | `DesktopView` displays a frame and an animated `AgentPointer`. Try Bot, Arrow and Laser with Next target. Use `ControlBar` to pause, take control, hand back or end the local demonstration. |
| Code | `ThreadSidebar` keeps the open conversation visible in a folded project. Select a thread to see its `ChangeReview`, expand a file and mark it reviewed. |
| Runs | `AgentRuns` presents parallel work in Live status, Expand, Details, Controls, Progress and Merge views. Play advances the demo, Step pauses and advances one second, and Replay resets the runs. Try retrying Tests in Controls, then inspect Merge. |
| Characters | Choose what the characters do and which species they are, let a crew hand work over, answer a bubble, react to a message and pet anyone. |
| AI models | Eleven widgets with a script that stands in for the model: comparing answers, uncertain words, prompts with gaps, memories, pictures, scores, handoffs, screen steps, sources, spending and tool permissions. |

Use [the interactive example](examples/agent_runs.rs) or open `?section=runs` in the browser gallery. Supply your own `AgentRun` snapshots with stable IDs via `set_runs`, consume `take_action()` to route commands to your task runner and publish its updated state. Use `set_summary` for combined output. The card keeps expansion and keyboard focus by run ID when rows change order.

For a read-only view of a local folder use `./scripts/dev.sh preview file_browser -- --folder ./examples`. This [desktop adapter](examples/file_browser/local.rs) loads folders and previews on a worker thread and skips symlinks. The [shared gallery](examples/gallery/browser.rs) uses in-memory files. See [portable widget integration](docs/PORTABLE.md#shared-components) for connecting another source.

The samples use local data. The host handles file access, message delivery, audio capture, calendar synchronization and meeting links. Use `AdaptivePanel::new(label, widget)` to replace a panel that exceeds its height budget with a pill. Set its viewport, share the host layer stack and paint open panels last.

### Headless 2× PNG Snapshots & Demo GIFs (No Display Required)

Every example supports headless 2× Retina rendering with automated geometry & contrast probing:

```sh
cargo run --example dashboard -- --snapshot .private/evidence/dashboard-dark.png
cargo run --example dashboard -- --snapshot .private/evidence/dashboard-light.png --light
```

To regenerate the demo GIFs locally, all of them or only the ones you name (requires macOS + `ffmpeg`):

```sh
./scripts/record-demos.sh
./scripts/record-demos.sh companion image-generation
```

---

## Built for AI-Assisted UI Creation

Want Claude, Codex/GPT, Gemini, or Cursor to build crisp, bug-free Rust UIs with `rusty-gui`? Point your agent directly at:

| Document | Purpose |
|---|---|
| **[`docs/AI-GUIDE.md`](docs/AI-GUIDE.md)** | Widget and animation picker for every need, design token cheatsheet, copy-paste recipes, anti-patterns, and a 4-step self-verification loop |
| **[`AGENTS.md`](AGENTS.md)** | Engineering rules: Rule 0 zero dependencies, MSRV 1.85, `:focus-visible`, and mandatory TDD + `probe::audit_tree` + visual inspection workflow |
| **[`llms.txt`](llms.txt)** | Standard machine-readable repository map for LLM coding tools |
| **[UI research](docs/UI-RESEARCH.md)** and **[practical examples](docs/UI-DESIGN-EXAMPLES.md)** | Sources, width budgets and contrast measurements across every preset |
| **[`docs/UI-DESIGN.md`](docs/UI-DESIGN.md)** & **[`docs/UI-CHECKLIST.md`](docs/UI-CHECKLIST.md)** | Token specifications and automated/visual acceptance criteria |

Because `rusty-gui` ships with `HeadlessHost` and `probe::audit_tree`, an AI agent can verify zero overlaps, valid 24px/44px hit targets, concentric padding, WCAG AA contrast across Dark/Light × Desktop/Compact, and visually inspect 2× PNGs right inside its test loop — without needing a live display server.

---

## Widget & Subsystem Catalog

- **Code views:** `CodeEditor`, `DiffView`, `CommitGraph`
- **Inputs & Pickers:** `Button`, `IconButton`, `TextBox`, `TextEditor`, `SearchField`, `ComboBox`, `PickList` (layer-aware dropdown), `DatePicker`, `Checkbox`, `Radio`, `Switch`, `Slider`, `VerticalSlider`, `ColorPicker`, `ThemeSelector`, [`ModelPicker`](examples/model_picker.rs)
- **Navigation & Workspace:** `Tabs`, `DocumentTabs`, `TitleBar` (custom window chrome), `SegmentedControl`, `MenuBar`, `ContextMenu`, `MenuButton`, `Scrollable`, `VirtualList` (100k+ rows), `DragList`, `DropZone`, `PaneGrid`, `SplitView`, `Row`, `Column`, `Container`, `Stack`, `Grid`, `Responsive`, `Rule`, `Space`, `Themer`, `MouseArea`, `Hover`, `Opaque`, `Sensor`, `Lazy`, `Component`
- **Motion & Animation:** `Spring` (analytical critically damped), `Keyframe`, `AnimationTimeline`, `stagger_delay`, `Interpolate` (`f32`, `Point`, `Color`, `Size`, `Rect`, `CornerRadii`), `Animated`, `Easing`, `Pace`, `SpringlessTransition`, `Fade`, `Slide` (`SlideDirection`), `Collapse`, `Crossfade`, `Transition`, smooth `Dialog`/`Sheet`/`PromptCard` (`open_animated`), smooth `Scrollable`/`VirtualList` scrolling
- **Content & Media:** `Text`, `RichText`, `MarkdownView`, `CodeBlock`, `Terminal`, `Card`, `Tile`, `TileStrip`, `List`, `Table`, `Badge`, `Dot`, `Chip`, `Notice`, `EmptyState`, `Avatar`, `PageHeader`, `SectionTitle`, `Eyebrow`, `Toolbar`, `Details`, `Image` (PNG/JPEG/BMP/PPM/GIF), `AnimatedImage` (GIF), `QrCode`, `VectorCanvas`, `RichTextEditor`, `DiagramEditor`, [`MediaPlayer`](docs/site/files-and-media.md), [`PdfView`](docs/site/files-and-media.md), `Icon`
- **Data Viz & Agent Activity:** `Sparkline`, `StatTile`, `Bars`, `Meter`, `ProgressBar`, `RingGauge`, `DualRing`, `ProgressRing`, `Heatmap`, `UptimeStrip`, `Timeline`, `Skeleton`, `SkeletonText`, `StatusDot`, `StatusPill`, `ActivityRail`, `AgentCard`
- **Characters & Reactions:** [`Companion`](docs/site/characters.md), `CompanionBubble`, `CompanionCrew`, `CompanionPeek`, `ReactionPicker`, `ReactionBurst`, `Celebration`, `MoodMeter`
- **Working with AI Models:** [`ResponseCompare`](docs/site/ai-widgets.md), `TokenView`, `PromptTemplate`, `MemoryList`, `ImageGeneration`, `EvalBoard`, `HandoffGraph`, `ComputerSteps`, `RetrievalView`, `CostMeter`, `ToolCatalog`
- **Voice & Sound:** [`Orb`](docs/site/voice.md), `Waveform`, `SoundTrack`, `RecordButton`, `LiveCaptions`
- **Living Figures:** [`AnimatedNumber`](docs/site/figures.md), `BarChart`, `ActivityCalendar`, `Gauge`, `GlowFrame`
- **Fields for More Than Text:** [`TagInput`](docs/site/fields.md), `CodeInput`, `NumberField`, `StarRating`, `RangeSlider`, `PathSlider`, `PullLever`, `DateRangePicker`, `CommandDial`
- **Parts of an App:** [`MapView`](docs/site/parts.md), `PullUpSheet`, `Shelf`, `PictureCard`, `SlotPicker`, `VariantPicker`, `Basket`, `PaymentField`, `SyncedLyrics`, `HouseModel`, `TearTicket`
- **Creative Tools:** [`VideoTimeline`](docs/site/creative.md), `MixerDesk`, `PianoRoll`, `PhotoStage`, `AdjustStrip`, `ToneHistogram`, `GradingWheels`, `CurveEditor`, `NodeFlow`, `SketchPad`, `StickerMaker`, `PotteryWheel`
- **Glance Cards:** [`GlanceBoard`](docs/site/glance-board.md) and small, medium and large cards for [travel](docs/site/glance-travel.md), the [home](docs/site/glance-home.md), [body and health](docs/site/glance-body.md), [time and money](docs/site/glance-time.md), [free time](docs/site/glance-free.md), [work](docs/site/glance-work.md), [daily life](docs/site/glance-daily.md): `WeatherCard`, `Thermostat`, `ActivityRings`, `TimerCard` and more
- **Charts:** [`SeriesChart`](docs/site/charts.md) for lines, bars and areas, with a guide to the others
- **Places & Scenes:** [`WeatherPanel`](docs/site/scenes.md), maps, daylight and tides
- **Messages, Tours & Boards:** [`ToastStack`](docs/site/guides.md), `GuidedTour`, `Stepper`, `KanbanBoard`, `CompareSlider`
- **Overlays & Native OS:** `Dialog` (with dirty guard), `Sheet`, `Overlay`, `PromptCard`, `Popover`, `Tooltip`, `FileDialog`, `files` (choose, read, save and transfer in parts, also in browsers), `NativeMenuBar`, `TrayMenuConfig`, `AccessibilityTree`
- **Pure-`std` Core Subsystems:** `color` (OKLCH), `theme` & `theme_presets`, `animation`, `font` & `ttf`, `paint` & `scene` & `renderer`, `graphics`, `image` & `png`, `layout_engine`, `text` & `clipboard`, `input` & `overlay`, `tree` & `runtime` (async executor + `FakeClock`), `markdown`, `terminal` (VT100 + POSIX PTY), `ipc` (JSON, HTTP/1.1, WebSocket RFC 6455, Unix JSON-RPC), `probe`

---

## Platform Support

| Platform | Windowing & Graphics | Status |
|---|---|---|
| **macOS** | Pure `extern "C"` AppKit, Metal GPU (with CPU fallback), CoreText emoji/CJK, `NSTextInputClient` IME, `NSMenu`/`NSOpenPanel`/`NSDraggingDestination`, Accessibility bridge | Native CI & offscreen Metal GPU verified |
| **Linux** | Runtime `dlopen("libX11.so.6")` X11 windowing + IBus/Fcitx input methods, dead keys and Compose + headless CPU/PNG + POSIX PTY (compiles without `libx11-dev` installed) | Headless CI verified; used by hand on virtual X11 desktops with and without a compositor |
| **Windows** | Pure `extern "system"` Win32 (`user32` / `gdi32` / `shell32`) GDI windowing + `WM_DROPFILES` | Native Windows CI verified; live window testing welcome |
| **Web** | WebAssembly + Canvas 2D + accessibility DOM, semantic HTML/CSS | Node and Chrome checks |
| **iOS** | UIKit, Core Graphics, Core Text | Simulator smoke test and unsigned arm64 device build |
| **Android** | Android Canvas and JNI | ARM64 and x86_64 APK builds, device test script |
| **Headless (All OS)** | `HeadlessHost` 64×64 tiled CPU renderer, PNG export, `probe::audit_tree` | Verified on Linux, macOS & Windows CI |

---

## Documentation

The [documentation site](https://aotricx.dev/rusty-gui/) has the guides, the widget catalog, every theme token, the API reference and the gallery running in the page. It is generated from this repository by [`scripts/docs.sh`](scripts/docs.sh), as [docs/SITES.md](docs/SITES.md#build-the-documentation-site) describes.

- [docs/AI-GUIDE.md](docs/AI-GUIDE.md) — AI Builder's Handbook & Widget Picker
- [AGENTS.md](AGENTS.md) — Contributor & AI Agent Engineering Rules
- [docs/UI-DESIGN.md](docs/UI-DESIGN.md) — OKLCH Color System, Surfaces, Geometry, Motion & `:focus-visible`
- [docs/UI-CHECKLIST.md](docs/UI-CHECKLIST.md) — Verification Checklist
- [docs/UNTRUSTED-INPUT.md](docs/UNTRUSTED-INPUT.md) — Untrusted input and adding a remote capability safely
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
