# AI Builder's Guide to `rusty-gui`

> **Designed for AI coding agents (Claude, GPT/Codex, Gemini, Cursor) and human developers alike.**
> Read this guide to build calm, accessible, zero-dependency Rust desktop UIs on the first try — with automated layout verification and headless 2× visual inspection built right into the crate.

---

## 1. The 30-Second Mental Model

`rusty-gui` gives you **two complementary ways** to build UIs, both backed by the same OKLCH design system, TrueType/CoreText font engine, SDF 2D painter, Metal GPU / tiled CPU renderer, and automated geometry prober:

1. **Direct Stateful `Widget` Composition** (best for dashboards, tools, editors, galleries, and custom controls):
   - Every control implements `rusty_gui::Widget` (`id`, `measure`, `layout`, `paint`, `handle_event`, optional `ime_cursor_rect`).
   - Lay out children with `Rect` or `src/layout_engine/` (`solve_flex`, `solve_grid`, `solve_split`, `solve_scrollable`) or container widgets (`Row`, `Column`, `Container`, `Stack`, `Grid`, `Responsive`, `PaneGrid`, `Scrollable`).
   - Pass `&UiContext` everywhere. Read state directly from widgets (`btn.was_clicked()`, `input.value()`, `tabs.selected()`, `selector.take_changed()`).
2. **Reactive Elm-Style `Application` + `ApplicationHost`** (best for async, message-driven apps):
   - Implement `rusty_gui::Application` (`init`, `update -> Task<M>`, `view -> Element<'_, M>`, `subscription -> Subscription<M>`, `theme`, `title`).
   - Run through `ApplicationHost<A>` (which itself implements `Widget`, so it plugs straight into `run_window` and `HeadlessHost`!).

Import everything cleanly with:

```rust
use rusty_gui::prelude::*;
```

---

## 2. Complete Widget Picker ("Need X? Use Y")

Pick the right built-in widget instead of hand-drawing chrome from scratch.

### Inputs & Actions
| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Standard button | `Button` | `Button::new("Save").with_variant(ButtonVariant::Primary \| Secondary \| Ghost \| Danger).with_size(ButtonSize::Sm \| Md \| Lg)`, `was_clicked()` |
| Icon-only button | `IconButton` | `IconButton::new(IconName::Plus, "Add").with_variant(...)`, `was_clicked()` |
| Single-line text input | `TextBox` | `TextBox::new().with_placeholder("...").with_value("...").with_error(bool)`, `value()`, `set_value(...)`, blinking caret + selection + IME + undo/redo |
| Multi-line text editor | `TextEditor` | `TextEditor::new().with_value("...")`, word wrap, vertical scroll, line/word navigation, undo/redo, clipboard |
| Source code editor, read-only file viewer | `CodeEditor` | `CodeEditor::new(text, Lang::Rust)`, `read_only(true)`, `wrapped(true)`, `find_for("x")`, `goto_line`, `take_changed`; multi-cursor (Alt+click, Primary+D), find/replace (Primary+F/H), syntax colours from theme tokens |
| File diff (unified / side by side) | `DiffView` | `DiffView::new(DiffModel::from_texts(old, new, DiffOptions::default()))` or `DiffModel::from_patch(&parse_patch(text)[0])`, `with_layout`, `next_hunk`, folds expand on Enter or click |
| Commit history with lanes | `CommitGraph` | `CommitGraph::new(Vec<Commit>).with_has_more(true)`, `selected_ids`, `take_activated`, `take_load_more`, `append`, `set_filter` |
| Search input w/ clear | `SearchField` | `SearchField::new().with_placeholder("Search")`, `query()`, `take_changed()`, `clear_query()` |
| Searchable dropdown | `ComboBox` | `ComboBox::new(options)`, live filtering, keyboard + pointer popup |
| Dropdown select | `PickList` | `PickList::new(options).with_placeholder("Choose").with_layers(stack)`, `set_viewport(window)`, `selected()`, `take_changed()`, `set_options(..)`; arrows, Home/End, Enter/Space, Escape, type-ahead, outside-press dismissal; the popup paints and hit-tests above later siblings in `Column`/`Row`/`Stack` and escapes `Scrollable` viewports |
| Date input + calendar | `DatePicker` | `DatePicker::new(SimpleDate::new(2026, 6, 18))`, ISO input + Gregorian popup |
| Checkbox (tri-state) | `Checkbox` | `Checkbox::new("Alerts").with_checked(true)`, `is_checked()` |
| Radio option | `Radio` | `Radio::new("Private", selected)`, `was_selected()` |
| Toggle switch | `Switch` | `Switch::new("Auto-save").with_on(true)`, `is_on()` |
| Horizontal slider | `Slider` | `Slider::new(0.0..=100.0, 50.0).with_step(1.0)`, `value()` |
| Vertical slider | `VerticalSlider` | `VerticalSlider::new(0.0..=100.0, 68.0)`, `value()` |
| HSB color picker | `ColorPicker` | `ColorPicker::new(color)`, live 2D shade + hue slider + hex input |
| Full theme switcher | `ThemeSelector` | `ThemeSelector::new().with_selection(sel)`, `take_changed()`, `active_theme()` |

### Navigation, Layout & Containers
| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Segmented switch | `SegmentedControl` | `SegmentedControl::new(vec![SegmentOption::new("day", "Day"), ...])`, `selected()`, `take_changed()` |
| Page tabs | `Tabs` | `Tabs::new(vec![TabItem::new("id", "Label")]).with_variant(TabsVariant::Underline \| Pill)`, `selected()` |
| Closable document tabs | `DocumentTabs` | `DocumentTabs::new(vec![DocumentTab::new("id", "Index").with_dirty(true)])`, `open(...)`, `take_closed()`, `take_add_requested()` |
| Application menu bar | `MenuBar` | `MenuBar::new(vec![("File", items), ...])`, `take_action()` |
| Right-click context menu | `ContextMenu<W>` | `ContextMenu::new(child, items)`, `take_action()` |
| Dropdown menu button | `MenuButton` | `MenuButton::new("Actions", items)`, `take_action()` |
| Scrollable viewport | `Scrollable<W>` | `Scrollable::new(child)`, clipped viewport, scrollbars, nested wheel remainder, `scroll_to_smooth` / `scroll_to_rect_smooth` |
| 100k+ row virtual list | `VirtualList` | `VirtualList::new(count, row_height, renderer)`, O(visible + overscan), `scroll_to_row_smooth` |
| Reorderable drag list | `DragList` | `DragList::new(vec![DragItem::new("id", "Title")])`, pointer + `Alt+Up/Down`, `take_reordered()` |
| OS file drop zone | `DropZone` | `DropZone::new("Drop files here")`, handles `Event::FileDrop`, `take_dropped()` |
| Recursive split panes | `PaneGrid` | `PaneGrid::new(...)`, drag-resizable dividers, split/close/maximize/restore |
| Master-detail split | `SplitView` | `SplitView::new(items)`, responsive list/detail view |
| Flex / Grid / Stack / Box | `Row`, `Column`, `Container`, `Stack`, `Grid`, `Responsive` | Backed by `layout_engine`, full focus & event routing |
| Dividers & spacers | `Rule`, `Space` | `Rule::horizontal()`, `Rule::vertical()`, `Space::new(w, h)` |
| Subtree theme override | `Themer<W>` | `Themer::new(theme, child)` |
| Pointer / hover / opaque | `MouseArea<W>`, `Hover<W>`, `Opaque<W>` | Custom pointer actions, cursor overrides, event absorption |
| Animations & wrappers | `Fade<W>`, `Slide<W>`, `Collapse<W>`, `Crossfade<A, B>`, `Transition` | Calm 120–240ms bounce-free wrappers, analytical `Spring`, `Keyframe`/`AnimationTimeline`, `stagger_delay`, `motion.reduced` |
| Viewport & memoization | `Sensor`, `Lazy`, `Component` | Viewport observation, memoized subtrees, local component state |

### Content, Surfaces & Rich Media
| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Selectable text | `Text` | `Text::new("...")`, wrapping, ellipsis, drag select, `Cmd/Ctrl+C` |
| Formatted editing (notes, mail, messages) | `RichTextEditor` | `RichTextEditor::new().with_people(people)`, `set_markdown` / `set_html` / `set_prosemirror`, `markdown(ImageSyntax)` / `html()` / `prosemirror()`, `take_changed()`, `editor_mut()` for toolbar commands |
| Excalidraw diagrams | `diagram::DiagramEditor` | `DiagramEditor::with_scene(Scene::parse(text)?)`, `state_mut()`, `scene.to_json_string()`, `export_png` / `export_svg` |
| Styled text + links | `RichText` | `RichText::new(vec![TextSpan::new("...").bold(), TextSpan::link("id", "Docs")])`, `take_activated_link()` |
| Full Markdown document | `MarkdownView` | `MarkdownView::new(markdown_str)`, headings, tables, blockquotes, links, tasks, embedded `CodeBlock`s |
| Syntax-highlighted code | `CodeBlock` | `CodeBlock::new(Language::Rust, source)`, line numbers + Copy button |
| Full terminal emulator | `Terminal` | `Terminal::new()` + `with_pty(pty)` / `with_clipboard`; alternate screen, scroll regions, wide/emoji/combining cells, SGR + truecolor, mouse 1000/1002/1003 (legacy, 1005, 1015, SGR 1006), bracketed paste, focus events, kitty keyboard flags, OSC 0/2/4/7/8/10-12/52 (52 denied unless `ClipboardAccess` allows it), DA/DSR/CPR/DECRQM/DECRQSS/XTVERSION replies, reflow resize, search, link detection, `serialize()`/`restore()` (including a held 2026 frame), keypad-aware `encode_key_at` (`KeyDown.keypad`). Use a fixed-pitch family: `font::set_family(FontRole::Mono, ..)`. Headless-test via `TerminalState::feed_bytes` |
| Card / Tiles | `Card`, `Tile`, `TileStrip` | `Card::new().with_title("...").with_subtitle("...").with_footer("...")` |
| Structured list | `List` | `List::new(vec![ListRowItem::new("id", "Title")]).with_variant(ListVariant::Inset \| Default \| Dense)` |
| Sortable data table | `Table` | `Table::new(columns, rows)`, column sort + keyboard nav |
| Badges, chips, banners | `Badge`, `Dot`, `Chip`, `Notice`, `EmptyState` | Semantic `Tone::{Neutral, Accent, Info, Success, Warning, Danger}` |
| User avatar + presence | `Avatar` | `Avatar::new("Ada Lovelace").with_size(AvatarSize::Md).with_status(AvatarStatus::Online)` |
| Headers & key-values | `PageHeader`, `SectionTitle`, `Eyebrow`, `Toolbar`, `Details` | Clean typographic hierarchy |
| Decoded image display | `Image` | `Image::new(Arc<ImageData>).with_fit(ContentFit::Contain \| Cover \| Fill \| ScaleDown \| None)` + `decode_png`/`decode_bmp`/`decode_ppm` |
| Scannable QR code | `QrCode` | `QrCode::new("https://example.com")` (versions 1–10, L/M/Q/H) |
| Custom 2D vector canvas | `VectorCanvas` | Implement `CanvasProgram` with `PathBuilder`, `Fill`, `Stroke`, `GeometryCache` |
| Vector icons | `Icon` | `Icon::new(IconName::Search)` (crisp 24-unit strokes) |

### Data Visualization & Agent Activity
| Need | Widget | Key Constructors & Methods |
|---|---|---|
| Sparkline w/ scrub | `Sparkline` | `Sparkline::new(values).with_goal(v)` |
| Stat KPI card | `StatTile` | `StatTile::new("Coverage", "84 km").with_delta(16.4)` |
| Bar chart | `Bars` | `Bars::new(values)` |
| Progress / segmented bar | `ProgressBar`, `Meter` | `ProgressBar::new(0.62)`, `Meter::new(0.62).with_label("Compute").with_value("62%")` |
| Ring / dual ring gauge | `RingGauge`, `DualRing`, `ProgressRing` | `RingGauge::new(0.72).with_readout("72%")`, `DualRing::new(0.88, 0.54)`, `ProgressRing::new(None)` |
| Heatmap / Uptime / Timeline | `Heatmap`, `UptimeStrip`, `Timeline` | Keyboard-navigable, WCAG-verified |
| Loading placeholders | `Skeleton`, `SkeletonText` | Calm shimmer respecting `motion.reduced` |
| Agent status & activity | `StatusDot`, `StatusPill`, `ActivityRail`, `AgentCard` | `ActivityState::{Idle, Queued, Working, NeedsInput, Done, Failed}` |

### Overlays & Native Desktop
| Need | Widget / API | Notes |
|### Canvas layers, blur, civil time and routing (library additions)

| Need | API |
|---|---|
| Rotated / faded / scaled group of drawing | `canvas.draw_layer(bounds, Transform2D::rotate_about(angle, pivot), opacity, \|c\| ...)`, `draw_rotated`, `draw_with_opacity`; blit a `Pixmap` with `draw_pixmap`, `draw_pixmap_rotated`, `draw_pixmap_transformed` |
| Widget subtree into a `Pixmap` (drag preview, fade) | `render_widget(&widget, bounds, ctx, scale)` / `render_to_pixmap(bounds, scale, \|c\| ...)`, then blit; `pixmap.canvas_at(origin)` paints window coordinates into a small pixmap |
| Scrim / frosted surface | `canvas.blur_backdrop(rect, radii, radius)`, `canvas.draw_frosted(rect, radii, radius, tint)`, `pixmap.blur(radius)`; cost is independent of radius and of `motion.reduced` |
| Dashed outline | `canvas.stroke_dashed_rounded_rect(rect, radii, width, color, dash, gap)` |
| Wrapped, centered text | `canvas.draw_text_centered(...)`, `canvas.draw_text_wrapped(text, rect, &WrappedText::new(..).centered())`, `measure_wrapped(...)` |
| Embedded editor | `TextEditor::new().with_frameless(true)`, `set_placeholder`, `content_height()` |
| Heading as selectable text | `RichText::new(spans).with_font_size(theme.type_scale.heading)` / `.with_scale(f)` |
| Container event routing | `Router<K>::route(container_id, &mut [RouteItem], event, ctx)` |
| Local time and dates | `civil::local_utc_offset(unix)`, `civil::TimeZone::parse_tzif`, `CivilDateTime::from_unix(..)`, `format_relative_day`, `format_age` |
| Installed fonts and a user-chosen family | `font::installed_families()` (names + faces), `font::set_family(FontRole::Ui, Some("Inter"))`, `FontRole::Mono` for `Terminal` / `CodeBlock`, `None` restores defaults, `font::apply_settings(&FontSettings { ui, mono })`; then `handle.request_redraw()`. Missing glyphs fall back to the built-in faces; `FontWeight::Bold`, `font::with_text_style(role, FontStyle::Italic, ..)`, `Canvas::draw_text_styled` |
| Custom title bar | `WindowConfig::desktop(..).with_chrome(WindowChrome::custom(40.).with_controls_side(ControlsSide::Left).with_controls_style(ControlsStyle::Circles).with_title_bar_color(Some(c)))` (a custom bar gets the whole window, no outer padding), draw it with `TitleBar::new(title, chrome, handle.clone())`, change it live with `handle.set_chrome(..)`, `handle.set_title(..)`, `handle.request_control(WindowControl::Minimize)`. Per-platform behaviour: `platform::chrome` module docs. Headless: `host.title()`, `host.chrome()`, `host.take_control_requests()` after `pump_wakes()` |
| Read pixels of the presented frame (eyedropper) | `handle.set_frame_capture(true)`, then `handle.read_pixel(pos)` / `handle.last_frame()`; `HeadlessHost::read_pixel` / `last_frame`; `Canvas::read_pixel`, `Pixmap::read_logical` |
| Host-grade child processes | `PtyCommand::new("/bin/sh").args(["-c", "..."]).cwd(d).env(k, v).size(120, 40)`; `NativePty::spawn_command(&cmd, Some(waker))` (`PosixPty` / Windows `ConPty`); `pid()`, `signal_group(PtySignal::Term \| Int \| Kill)`, `exit_status()`, `wait_exit(t)`, `try_read()` / `wait_output(t)` (bounded queue, backpressure, never drops), waker fires on output and exit |
| Find processes again after a restart | `proctable::find_by_marker("MYAPP_TAG", value)`, `proctable::list(Some(var))`, `listening_ports_of(pid)`, `capabilities()` says what the OS hides (SIP binaries and other users are `Marker::Unreadable`; Windows has no argv/cwd/env) |
| Shut down cleanly on Ctrl+C / SIGTERM / SIGHUP / console close | `signals::install()?.recv()` or `recv_timeout(d)` from a loop or reader thread (self-pipe on Unix, condvar on Windows; nothing polls); `Signal::Interrupt \| Terminate \| Hangup \| Break \| Close \| Logoff \| Shutdown` |
| One process, not its group | `process::signal_process(pid, GroupSignal::Term)` (Unix), `terminate_process(pid)` (all), `group_alive(pgid)`, `assign_to_kill_on_close_job(pid)` (Windows job, no-op on Unix); `ProcessInfo::start_time_ms` with the pid identifies a process across pid reuse |
| Process that outlives the app | `DaemonDir::new(dir)?.spawn("name", DaemonCommand::new(exe).inherit(fd), timeout)`; the daemon calls `daemon::publish_endpoint(&Endpoint::Unix(path))`; later `dir.find("name")` and `dir.connect("name")` |
| Watch a folder tree | `Watcher::new(root, Duration::from_millis(150), window_sink(&handle))`; widgets decode `WatchEvent::from_event(&ev)`; `rescan` means re-read the tree |
| Wake a window from any thread | `let h = WindowHandle::new(); run_window(config.with_handle(h.clone()), w)`; then `h.wake()`, `h.request_redraw()`, `h.post_user_event(tag, data)`, `h.post_event(ev)`, `h.waker()` (an `Arc<dyn Fn() + Send + Sync>`); widgets receive `Event::Wake` / `Event::User`. Headless: `host.handle()` + `host.pump_wakes()` |
| Non-blocking file dialogs | `FileDialog::new().pick_file_async(&handle)` -> `DialogRequestId`; result arrives as `Event::FileDialog(FileDialogEvent { request, outcome })`; `pick_*_channel(Some(&handle))` returns a `Receiver` instead |
| Animation discovered in layout | `fn wants_tick(&self) -> bool` on `Widget` (default `false`); hosts poll it after every layout pass; containers forward to children |
| Pointer timestamp and kind | `event.pointer_info()` inside `handle_event` -> `PointerInfo { time_ms, kind: Mouse \| Touch \| Pen }`; tests: `HeadlessHost::dispatch_pointer(&ev, info)` |
| Clipboard images | `clipboard.read_image()` / `write_image(&png_bytes)` |
| Own hit-testing and selection on styled text | `TextLayout::styled(text, size, weight, wrap, limit, &[StyleRun::new(range, weight)])`, `hit_test`, `caret_rect`, `selection_rects`, `selection_on_lines` |
| Search highlights / external selection | `RichText::with_highlights([Highlight::new(range).active()])`, `set_selection(range)`, `plain_text()`, `text_layout()` |

---|---|---|
| Anchored popover | `Popover<T, C>` | Collision flipping/clamping + `LayerStack` |
| Modal dialog / sheet | `Dialog`, `Sheet`, `PromptCard`, `Overlay` | Dirty-guard support, Escape/outside dismiss via `LayerStack`, smooth `open_animated(ctx)` entrances |
| Passive tooltip | `Tooltip` | Desktop hover + `:focus-visible`, never blocks clicks |
| Native file picker | `FileDialog::new().pick_file()` / `save_file()` | macOS `NSOpenPanel`/`NSSavePanel` FFI |
| Native menu bar & tray | `install_menu_bar(&bar)`, `install_tray(&cfg)` | macOS `NSMenu`/`NSStatusItem` FFI |

---

> Code views draw on the `FontRole::Mono` family; call `font::set_family(FontRole::Mono, Some("Menlo"))` (or another installed fixed-pitch family) at startup, otherwise the interface font is used and columns will not align.

## 3. Design Token Cheatsheet (Never Hardcode Values!)

Always pull colors, radii, spacing, heights, and type sizes from `ctx.theme`:

```rust
let t = ctx.theme;
let p = &t.palette;
let s = t.spacing;
```

### Surfaces & Ink (`theme.palette`)
- **Surfaces (elevation ladder):** `p.bg` (app canvas) -> `p.surface_sunken` (input wells, code, tracks) -> `p.surface` (cards) -> `p.surface_raised` / `p.surface_control` (raised controls) -> `p.surface_overlay` (menus/dialogs)
- **Interactive states:** `p.hover`, `p.press`, `p.selected`
- **Borders:** `p.border_subtle` (hairlines/dividers), `p.border` (default), `p.border_strong` (hover/emphasis)
- **Text:** `p.text` (primary, `>= 7:1`), `p.muted` (secondary, `>= 4.5:1`)
- **Accent & Semantic:** `p.accent` (solid fill), `p.accent_hover`, `p.accent_text` (text on `p.accent`), `p.accent_ink` (accent-colored text on neutral surface, `>= 4.5:1`), `p.focus` (focus ring & active input border, `>= 3:1`), `p.success`, `p.warning`, `p.danger`, `p.info`
- **Data series:** `data_color(t, 0..DATA_PALETTE_LEN)` (8 perceptually distinct WCAG-verified colors)

### Spacing (`theme.spacing` — 4px rhythm)
- `s.s0_5` (2px) · `s.s1` (4px) · `s.s1_5` (6px) · `s.s2` (8px) · `s.s3` (12px) · `s.s4` (16px) · `s.s5` (20px) · `s.s6` (24px) · `s.s8` (32px) · `s.touch_gap` (8px minimum compact separation)

### Radii (`theme.radii` — scales automatically with `CornerStyle`)
- `t.radii.xs` (4) · `sm` (6) · `md` (8 — buttons/inputs) · `lg` (12 — menus/tiles) · `xl` (16 — cards) · `xxl` (20 — dialogs) · `pill` (999)
- **Nested radius rule:** `let inner_radii = outer_radii.inner(inset);`

### Typography (`theme.type_scale`) & Heights (`theme.control_heights`)
- `meta` (11) · `label` (12) · `copy` (13) · `copy_lg` (15) · `heading` (20) · `display` (26)
- `xs` (24) · `sm` (28) · `md` (32 — desktop default) · `lg` (36) · `touch` (44 — compact default; use `ctx.control_height()`)

---

## 4. Copy-Paste App Recipes

### Recipe 1: Minimal Native Window + Headless Snapshot (see `examples/hello.rs`)

```rust
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

struct HelloApp {
    id: WidgetId,
    bounds: Rect,
    name: TextBox,
    greet: Button,
    status: String,
    focused_child: Option<WidgetId>,
}

impl HelloApp {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            name: TextBox::new().with_placeholder("Ada Lovelace"),
            greet: Button::new("Say hello").with_variant(ButtonVariant::Primary),
            status: "Enter a name and press Say hello.".into(),
            focused_child: None,
        }
    }
}
// Implement Widget: measure -> layout -> paint -> handle_event
// Run live: run_window(WindowConfig::desktop("Hello", 480, 260, Theme::default_dark()), HelloApp::new())
// Or snapshot headlessly:
//   let mut host = HeadlessHost::new(HelloApp::new(), Theme::default_dark(), 480, 260, 2.0, false);
//   assert!(host.audit().is_empty());
//   host.render_to_png(".private/evidence/hello.png")?;
```

### Recipe 2: Multi-Theme Live Switcher

```rust
// Inside your root widget:
if self.selector.take_changed() {
    self.theme = self.selector.active_theme();
    // Pass &UiContext { theme: &self.theme, ..*ctx } to all children!
}
```

### Recipe 3: Reactive Elm `Application` with Async `Task::perform` / `Task::then`

See [`examples/reactive.rs`](../examples/reactive.rs) and `src/runtime/application.rs`:
- Return `Task::perform(future, Message::Loaded)` or chain sequential work with `Task::then`.
- Subscribe to timers (`Subscription::every`) or background workers (`Subscription::worker`) with automatic cancellation when the subscription leaves `subscription()`.
- Test async workflows deterministically with zero sleeps using `FakeClock` + `TestDriver`.

### Recipe 4: Pure-`std` Local AI / Daemon IPC

```rust
use rusty_gui::ipc::{HttpMethod, HttpRequest, http_request_tcp, parse_json};
use std::time::Duration;

let req = HttpRequest::new(HttpMethod::Get, "/health");
let res = http_request_tcp("127.0.0.1:8080", &req, Duration::from_secs(5))?;
let json = parse_json(res.body_str()?)?;
```

Also available: `WsConnection::connect_tcp` (RFC 6455 WebSocket), `http_request_unix` (Unix sockets), and `RpcClient` (NDJSON JSON-RPC integrated with `Task`).

### Recipe 5: Pure-`std` Cryptography (`rusty_gui::crypto`)

```rust
use rusty_gui::crypto::*;

let mut rng = OsRandom; // unix and windows; use TestRandom in tests
let key = P256SecretKey::generate(&mut rng)?;
let sig = key.sign(b"message"); // RFC 6979, 64-byte r||s
assert!(key.public_key().verify(b"message", &sig));
let sealed = aes256_gcm_seal(&[0; 32], &[0; 12], b"aad", b"plaintext")?;
```

Provides SHA-256/512, HMAC-SHA-256, HKDF, AES-256-GCM, P-256 (ECDSA, ECDH, SPKI/raw/JWK), Ed25519 verification, base64url, hex, DEFLATE/gzip/zlib and OS randomness. Secret-dependent paths are constant time by construction; see the module docs for the exact posture. `OsRandom` uses `/dev/urandom` on Unix and `BCryptGenRandom` on Windows. Never invent a protocol on top of these without review.

### Recipe 6: HTTPS, Server-Sent Events and `wss://` (`rusty_gui::net`)

```rust
use rusty_gui::net::{HttpsClient, RedirectPolicy, Request, SseStream, WsClientConfig, connect_ws};
use rusty_gui::ipc::WsMessage;

let client = HttpsClient::new().with_redirects(RedirectPolicy::Follow { max: 5, same_host_only: false });
let res = client.send(&Request::get("https://api.example.com/v1/me")?.with_bearer(&token))?; // token never leaves that origin
let mut events = SseStream::open(&client, Request::get("https://db.example.com/feed.json")?, None)?;
while let Some(event) = events.next_event()? { /* event.event, event.data */ }
let mut ws = connect_ws("wss://relay.example.com/v1/host", &WsClientConfig::default())?;
ws.send(&WsMessage::Text("hello".into()))?;
```

TLS comes from the operating system (Network.framework on macOS, SChannel on Windows, the system OpenSSL loaded with `dlopen` elsewhere), always verifies the chain and the host name, and fails with `TlsError::Unavailable` rather than falling back to plaintext. Everything blocks: run it on a worker. `TlsConfig::with_root_pem` adds a trust anchor for private PKI and local fakes. See `src/net/tls/mod.rs` for the backend table and failure semantics.

---

## 5. Golden Rules & Common AI Anti-Patterns

| Do This | Never Do This |
|---|---|
| `ctx.is_focus_visible(self.id())` for outer focus rings | Drawing a focus box around buttons, tabs, or charts on mouse click |
| `parent_radii.inner(inset)` for nested fills/thumbs | Using the same radius on both parent and inset child (creates uneven seams) |
| `Rect::contains_half_open(pos)` for adjacent targets | Closed `contains` on touching rows/cells (shared edge matches two targets) |
| `ctx.control_height()` & `theme.spacing.touch_gap` | Hardcoding `32.0` height (fails `compact = true` 44px touch audits!) |
| `theme.palette.*` & `data_color(theme, idx)` | Hardcoding `Color::rgb(...)` literals inside widgets |
| `font::measure_text` for vertical & horizontal centering | Guessing `+ 6.0` pixel offsets for text placement |
| `canvas.push_clip(rect)` / `pop_clip()` around text & lists | Letting long strings bleed across borders or adjacent cards |
| `EventResponse.request_tick = animating` | Polling 60fps ticks when idle |
| Return `Result` / handle `Option` safely | Calling `.unwrap()` or `.expect()` in `src/` |

---

## 6. The 4-Step AI Self-Verification Loop

When generating or modifying ANY UI with `rusty-gui`, run this exact loop until clean:

1. **Compile & lint strictly:**
   ```sh
   cargo fmt --check && cargo clippy --all-targets -- -D warnings
   ```
2. **Audit geometry & contrast automatically across all 4 modes:**
   ```rust
   for mode in [ThemeMode::Dark, ThemeMode::Light] {
       for compact in [false, true] {
           let theme = if mode == ThemeMode::Dark {
               Theme::default_dark()
           } else {
               Theme::default_light()
           };
           let mut host = HeadlessHost::new(MyView::new(), theme, 960, 640, 2.0, compact);
           let findings = host.audit();
           assert!(findings.is_empty(), "{mode:?} compact={compact}: {findings:#?}");
       }
   }
   ```
3. **Render 2× Dark & Light PNGs headlessly:**
   ```sh
   cargo run --example my_app -- --snapshot .private/evidence/my-app-dark.png
   cargo run --example my_app -- --snapshot .private/evidence/my-app-light.png --light
   ```
4. **Visually inspect both PNGs** — verify margins, alignment, text wrapping/clipping, contrast, and calm visual hierarchy before declaring the UI finished!

## Desktop services (`rusty_gui::platform`)

`tray::Tray`, `notify::Notifier`, `keystore::KeyStore`, `single_instance::acquire`, `safe_open::open_or_reveal`, `process::{kill_process_group, ExitWatch}` and the in-crate `dbus` client are std-only. Services report through an `events::EventSink<T>`; use `events::window_sink(&handle)` to receive them as `Event::User` and decode with `T::from_event(&event)` (tags `0x5247_0001` tray, `0x5247_0002` notifications, `0x5247_0003` launch requests). Keystore and notification calls block: run them off the UI thread. `Tray::spawn` on macOS must run on the main thread. Tests use `Tray::fake`, `Notifier::fake`, `MemoryKeyStore` and `dbus::fake::FakeBus`; tests that touch the real desktop are `#[ignore]`.

System services (`platform::power`, `idle`, `metrics`, `permissions`) are std-only and blocking: call them from a worker thread, never the UI thread. Hold a `power::KeepAwake` for as long as the machine must stay up and drop it to release. `idle::idle_time()` is a point query. `metrics::Sampler` keeps the previous sample, so CPU, network, disk and per-process rates are `None` on its first call; a reading the OS cannot give is `None`, never zero, and `Machine::unavailable` says why. `permissions::status` never prompts; `request` shows the system prompt once and blocks for Microphone and Automation until the user answers. `crypto::{sha1, hmac_sha1, hotp, totp, TotpSecret}` exist for one-time passwords and legacy protocols only. `net::tls::upgrade` finishes an IMAP or SMTP `STARTTLS` exchange the caller already did on a `TcpStream`. See `examples/system_services.rs`.
