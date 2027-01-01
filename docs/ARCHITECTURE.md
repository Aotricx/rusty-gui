# Rusty GUI — zero-dependency architecture and implementation plan

> This historical design proposal describes the initial prototype. File references and proposed APIs reflect that baseline. For current usage, see the [README](../README.md) and [examples](../examples/).

## 1. Executive recommendation

**Build a declarative UI framework with persistent widget state, a shared layout and input pipeline, and an independent rendering scene consumed by interchangeable CPU and GPU backends.**

The decisive reason is that a single composed representation of each window can drive rendering, hit testing, keyboard navigation, accessibility, and automated geometry verification. This preserves Rusty GUI's strongest existing feature, its design-system enforcement, while making sophisticated applications practical.

Use the following architectural influences:

| Reference | Adopt |
|---|---|
| **GPUI** | Hitboxes, focus handles, action routing, primitive-specific GPU rendering, frame invalidation |
| **Makepad** | Recorded draw lists, instanced rendering, direct native graphics integration |
| **Existing Rusty GUI** | OKLCH themes, semantic tokens, analytical rasterization, TrueType implementation, geometry probes and visual verification |

These are behavioral and architectural references. Implement every component independently under Rule 0. The project explicitly requires this approach in `AGENTS.md:5–10`.

Primary references include the [GPUI window API](https://docs.rs/gpui/latest/gpui/struct.Window.html), [Zed's GPU rendering architecture](https://zed.dev/blog/videogame), [Makepad draw lists](https://raw.githubusercontent.com/makepad/makepad/main/platform/src/draw_list.rs), and [Makepad Metal backend](https://raw.githubusercontent.com/makepad/makepad/main/platform/hal/src/backend/apple/metal/mod.rs).

### Target architecture

```text
                        Application
               State + Message + update
                           │
                 Task / Subscription
                           │
                    view(&State)
                           │
                  Element<'a, M>
                           │
                 Tree reconciliation
                           │
                  Persistent widget
                  state and identity
                           │
                Measure → Layout
                           │
             ┌─────────────┼──────────────┐
             │             │              │
         LayoutNode     Hitboxes      Focus order
         + probes       + clips       + actions
             │             │              │
             └─────────────┼──────────────┘
                           │
                  Overlay placement
                           │
                    Scene recording
                           │
                Ordered draw commands
                           │
              ┌────────────┴────────────┐
              │                         │
        CPU renderer               GPU renderer
        Tiled RGBA                 Metal initially
              │                         │
       PNG / fallback             CAMetalLayer
              │                         │
              └────────────┬────────────┘
                           │
                      Window host
```

The central architectural invariant is that **widgets describe what should appear, while renderers own how pixels are produced**.

---

## 2. Repository assessment

The original prototype used Rust 2024, MSRV 1.85 and no third-party crates.

### 2.1 What is already worth preserving

| Existing subsystem | Assessment | Evidence |
|---|---|---|
| Color science | Strong foundation with sRGB, OKLab, OKLCH, gamut mapping and contrast calculations | `src/color.rs:89–170,206–313` |
| Theme generation | Two 12-step scales, semantic tokens, motion, density, typography and contrast checks | `src/theme.rs:66–179,437–635` |
| Geometry | Useful logical coordinate types, intersections, constraints and concentric radii | `src/geometry.rs:108–324` |
| Software renderer | Existing SDF rounded rectangles, borders, shadows, clipping and text rasterization | `src/paint.rs:60–118,198–365,451–625` |
| TrueType | Real font parser, compound glyphs, kerning and analytical coverage rasterization | `src/ttf.rs:1–7,48–115,214–343,657–771` |
| Typography | System font discovery and glyph bitmap caching | `src/font.rs:49–168` |
| PNG encoding | Self-contained RGBA PNG writer | `src/png.rs:11–80` |
| Probes | Existing containment, minimum target, overlap, padding and contrast checks | `src/probe.rs:46–180` |
| Overlay policy | Useful initial stack representation supporting popovers, modals and passive layers | `src/widget.rs:86–177` |
| TextBox | Functional single-line editing, caret hit testing, scrolling and visual states | `src/widgets/textbox.rs:19–31,263–290,316–618` |
| Verification | Existing behavior, pixel, contrast, motion and dependency tests | `tests/core_engine.rs:11–171`, `tests/textbox.rs:34–436`, `tests/theme_contrast.rs:7–71`, `tests/zero_deps.rs:5–44` |

The project already has substantial rendering and design-system infrastructure. Rewriting these components wholesale would discard useful work and create unnecessary regression risk.

### 2.2 Structural limitations

#### A. Widget identity, configuration and state are coupled

The current trait is effectively:

```rust
pub trait Widget {
    fn id(&self) -> WidgetId;

    fn measure(
        &self,
        constraints: Constraints,
        ctx: &UiContext<'_>,
    ) -> Size;

    fn layout(
        &mut self,
        bounds: Rect,
        ctx: &UiContext<'_>,
    ) -> LayoutNode;

    fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
    );

    fn handle_event(
        &mut self,
        event: &Event,
        ctx: &UiContext<'_>,
    ) -> EventResponse;
}
```

Source: `src/widget.rs:68–84`.

`TextBox` simultaneously owns its value, configuration, caret, hover state, press state, scrolling and layout rectangles. Its constructor allocates a fresh ID. See `src/widgets/textbox.rs:19–57`.

**Architectural consequence:** constructing a new widget during every application view would discard its interaction state and identity unless the application manually retained that widget.

The replacement needs three separate lifetimes:

- Application data survives application updates.
- Widget interaction state survives compatible view rebuilds.
- Declarative widget descriptions exist only while processing a view.

#### B. Composition requires application-specific engine code

The clearest evidence is `examples/textbox.rs`.

The showcase manually implements:

- Child focus ownership and Tab cycling, lines 108–141.
- Label and textbox measurement and positioning, lines 153–235.
- Child painting, lines 237–285.
- Event broadcasting and focus request merging, lines 288–337.

That is infrastructure every application would otherwise have to reproduce.

The current `layout.rs` supplies metadata and builders, with no general layout algorithm or compositional containers. See `src/layout.rs:34–112`.

#### C. Rendering is coupled directly to CPU pixels

`Canvas` contains a mutable `Pixmap` reference and a clipping stack. Painting operations immediately modify the underlying RGBA buffer. See `src/paint.rs:12–76,103–145,593–625`.

This prevents straightforward implementation of:

- GPU rendering.
- Draw-command batching.
- Retained vector geometry.
- Renderer-independent caches.
- Efficient damage tracking.
- Scene inspection and replay.
- Equivalent CPU and GPU rendering tests.

The existing software renderer should become the first consumer of a recorded scene.

#### D. Input routing is single-root and incomplete

The event model supports basic pointer motion, button events, keyboard events, committed text, focus, resize and ticks. The response contains four Boolean flags. See `src/event.rs:75–167`.

The macOS host forwards events directly to the root widget and interprets focus requests as requests for that root's ID. See `src/platform/macos.rs:234–257`.

Missing infrastructure includes:

- Pointer identities and capture.
- Pointer cancellation.
- Wheel and trackpad scrolling.
- Touch contacts.
- Cursor negotiation.
- Hit testing through composed transforms.
- Keyboard focus scopes.
- Semantic actions and shortcut routing.
- IME composition.
- Clipboard operations.
- File drag-and-drop.

`mouseDragged:` is currently registered to the same movement handler as `mouseMoved:`. This delivers movement but does not provide widget-level capture semantics. See `src/platform/macos.rs:448–478`.

#### E. The text engine is functional but limited

The implementation already has TrueType parsing, kerning and rasterization. It currently shapes a line by iterating Unicode scalar values and mapping each character to a glyph, incorporating pair kerning. See `src/font.rs:117–168`.

The current editor moves and deletes by `char` index. See `src/widgets/textbox.rs:481–595,621–629`.

Consequences include:

- A combining character can be deleted independently of its base.
- Joined emoji can be split by caret movement.
- Bidirectional text lacks visual navigation.
- Complex scripts lack contextual glyph substitution and positioning.
- There is no shared multiline layout or selection representation.
- Current glyph caching has no eviction budget.
- The built-in fallback draws essentially the same rectangular outline for each non-space character.

Evidence: `src/font.rs:49–70,178–251,266–282` and `src/ttf.rs:1–7`.

#### F. Application runtime and window lifecycle are missing

The macOS implementation uses a thread-local `RefCell<Option<LiveState>>` containing a single root widget, theme, focused ID and pixmap. See `src/platform/macos.rs:93–105,503–518`.

The drawing callback lays out the root, clears the pixmap, redraws it and presents through CoreGraphics. See `src/platform/macos.rs:263–341`.

There is no application-level message queue, asynchronous executor, subscription registry, multiple-window registry or frame scheduler.

Other operating systems currently return an unsupported-windowing error. See `src/platform/mod.rs:45–58`.

#### G. Headless and native behavior have already diverged

The headless host initializes focus to `None`, while macOS initializes focus to the root widget.

- `src/platform/headless.rs:49–59`
- `src/platform/macos.rs:506–517`

The headless host also stores an optional previous layout and only automatically lays out before dispatch when that cache is empty. Its event dispatch does not independently invalidate the cache on geometry-changing events. See `src/platform/headless.rs:86–118`.

The shared runtime must own these decisions.

---

## 3. Findings from the prototype

These findings informed the original roadmap. See the test suite for current behavior.

| Priority | Finding | Trigger and recommendation |
|---|---|---|
| P0 | Declared Rust minimum is inconsistent with the source | The manifest declares 1.85, while multiple files use let chains stabilized in 1.88. Preserve the declared minimum by replacing those expressions with compatible control flow and testing on 1.85. |
| P0 | Escape can dismiss through a blocking overlay | A nondismissible top modal over a dismissible lower layer causes `handle_escape` to find the lower layer. Resolve the top interactive layer first, then inspect its dismissal policy. |
| P1 | Passive layers influence outside-click consumption | The current `self.layers.len() > 1` includes passive tooltips. Count interactive layers or define explicit propagation policy. |
| P1 | Compact spacing conflicts with the design contract | `Density::Compact` assigns `s2 = 6`, while the design requires at least 8px between adjacent touch targets. Introduce a semantic minimum touch-gap token. |
| P1 | Geometry probes cannot represent intentional scrolling or stacking | The current audit treats ordinary children outside parent bounds and overlapping siblings as violations. Introduce explicit clipping and overlap policies. |
| P1 | Native Objective-C return ABI needs architecture-specific review | The current `msg_rect` casts ordinary `objc_msgSend` to a structure-returning function. Validate the correct dispatch ABI on Intel and Apple Silicon before extending the FFI. |
| P1 | Dependency enforcement can miss alternate manifest syntax | The line-oriented guard does not recognize dependency subtables such as `[dependencies.some_crate]`. Strengthen the guard and verify the resolved dependency graph. |

Evidence:

- `Cargo.toml:4–5`; `src/font.rs:93–94`; `src/paint.rs:528–529`; `src/png.rs:73–75`; `src/probe.rs:75–80`; `src/platform/macos.rs:408–410`; [Rust 1.88 release announcement](https://blog.rust-lang.org/2025/06/26/Rust-1.88.0/).
- `src/widget.rs:136–175`; existing happy-path coverage in `tests/core_engine.rs:142–171`.
- `src/theme.rs:298–323`; `docs/UI-DESIGN.md:45–53`.
- `src/probe.rs:61–88,157–179`.
- `src/platform/macos.rs:151–155`; Apple SDK `usr/include/objc/message.h:48–59,110–121`; [Apple Objective-C message dispatch](https://developer.apple.com/documentation/objectivec/objc_msgsend).
- `tests/zero_deps.rs:13–37`.

The ABI finding is an architecture-dependent risk identified by inspection. I did not reproduce a native crash.

---

## 4. Target source layout

Keep one crate initially. Splitting into a Cargo workspace would introduce unnecessary public boundaries while the core contracts are evolving.

The following is the proposed concrete module layout.

```text
src/
├── lib.rs
├── prelude.rs
├── application.rs
├── error.rs
│
├── color.rs
├── geometry.rs
├── theme.rs
├── event.rs
├── png.rs
│
├── core/
│   ├── mod.rs
│   ├── element.rs
│   ├── id.rs
│   ├── context.rs
│   ├── invalidation.rs
│   └── operation.rs
│
├── widget/
│   ├── mod.rs
│   ├── tree.rs
│   ├── state.rs
│   ├── reconcile.rs
│   └── legacy.rs
│
├── runtime/
│   ├── mod.rs
│   ├── driver.rs
│   ├── task.rs
│   ├── executor.rs
│   ├── worker.rs
│   ├── timer.rs
│   ├── subscription.rs
│   ├── mailbox.rs
│   ├── scheduler.rs
│   ├── clock.rs
│   └── testing.rs
│
├── input/
│   ├── mod.rs
│   ├── dispatch.rs
│   ├── hit_test.rs
│   ├── focus.rs
│   ├── capture.rs
│   ├── cursor.rs
│   ├── action.rs
│   ├── keymap.rs
│   ├── gesture.rs
│   ├── swipe.rs
│   └── drag_drop.rs
│
├── layout/
│   ├── mod.rs
│   ├── node.rs
│   ├── length.rs
│   ├── limits.rs
│   ├── flex.rs
│   ├── grid.rs
│   ├── stack.rs
│   ├── scroll.rs
│   ├── split.rs
│   └── responsive.rs
│
├── overlay/
│   ├── mod.rs
│   ├── stack.rs
│   ├── portal.rs
│   ├── placement.rs
│   └── dismissal.rs
│
├── scene/
│   ├── mod.rs
│   ├── primitive.rs
│   ├── recorder.rs
│   ├── clip.rs
│   ├── transform.rs
│   ├── batch.rs
│   ├── damage.rs
│   └── resource.rs
│
├── renderer/
│   ├── mod.rs
│   ├── backend.rs
│   ├── surface.rs
│   ├── atlas.rs
│   ├── stats.rs
│   └── cpu/
│       ├── mod.rs
│       ├── raster.rs
│       ├── tile.rs
│       ├── blend.rs
│       ├── image.rs
│       └── path.rs
│
├── text/
│   ├── mod.rs
│   ├── database.rs
│   ├── ttf.rs
│   ├── raster.rs
│   ├── shaping.rs
│   ├── paragraph.rs
│   ├── line_break.rs
│   ├── unicode.rs
│   ├── bidi.rs
│   ├── selection.rs
│   ├── buffer.rs
│   ├── editor.rs
│   ├── history.rs
│   ├── ime.rs
│   └── cache.rs
│
├── clipboard/
│   ├── mod.rs
│   └── memory.rs
│
├── graphics/
│   ├── mod.rs
│   ├── path.rs
│   ├── stroke.rs
│   ├── fill.rs
│   ├── mesh.rs
│   ├── tessellate.rs
│   ├── gradient.rs
│   ├── image.rs
│   └── cache.rs
│
├── animation/
│   ├── mod.rs
│   ├── transition.rs
│   └── timeline.rs
│
├── window/
│   ├── mod.rs
│   ├── id.rs
│   ├── state.rs
│   ├── registry.rs
│   ├── command.rs
│   └── frame.rs
│
├── accessibility/
│   ├── mod.rs
│   ├── node.rs
│   ├── tree.rs
│   └── action.rs
│
├── probe/
│   ├── mod.rs
│   ├── geometry.rs
│   ├── contrast.rs
│   ├── focus.rs
│   ├── clipping.rs
│   └── interaction.rs
│
├── platform/
│   ├── mod.rs
│   ├── headless.rs
│   ├── macos/
│   │   ├── mod.rs
│   │   ├── objc.rs
│   │   ├── app.rs
│   │   ├── window.rs
│   │   ├── view.rs
│   │   ├── events.rs
│   │   ├── display_link.rs
│   │   ├── clipboard.rs
│   │   ├── ime.rs
│   │   ├── cursor.rs
│   │   ├── accessibility.rs
│   │   ├── coregraphics.rs
│   │   └── metal/
│   │       ├── mod.rs
│   │       ├── ffi.rs
│   │       ├── device.rs
│   │       ├── surface.rs
│   │       ├── pipeline.rs
│   │       ├── buffer.rs
│   │       ├── texture.rs
│   │       └── shaders.metal
│   ├── linux/
│   │   ├── mod.rs
│   │   ├── x11.rs
│   │   ├── wayland.rs
│   │   └── clipboard.rs
│   └── windows/
│       ├── mod.rs
│       ├── win32.rs
│       ├── clipboard.rs
│       └── ime.rs
│
├── widgets/
│   ├── mod.rs
│   ├── text.rs
│   ├── button.rs
│   ├── checkbox.rs
│   ├── radio.rs
│   ├── toggle.rs
│   ├── slider.rs
│   ├── progress.rs
│   ├── row.rs
│   ├── column.rs
│   ├── container.rs
│   ├── stack.rs
│   ├── grid.rs
│   ├── split.rs
│   ├── pane_grid.rs
│   ├── scrollable.rs
│   ├── virtual_list.rs
│   ├── responsive.rs
│   ├── textbox.rs
│   ├── text_editor.rs
│   ├── rich_text.rs
│   ├── pick_list.rs
│   ├── combo_box.rs
│   ├── menu.rs
│   ├── context_menu.rs
│   ├── popover.rs
│   ├── tooltip.rs
│   ├── dialog.rs
│   ├── image.rs
│   ├── canvas.rs
│   └── table.rs
│
├── paint.rs              # Compatibility facade
├── font.rs               # Compatibility facade
└── ttf.rs                # Compatibility facade
```

Move `widget.rs`, `layout.rs`, and `probe.rs` to the corresponding directory `mod.rs` files in dedicated migration commits. Rust must never see both module representations simultaneously.

Keep existing public imports working during migration through re-exports. The current public surface is small enough to preserve deliberately. See `src/lib.rs:12–39`.

### Dependency direction

```text
color / geometry / theme
           ↓
text / graphics / scene
           ↓
core / widget / layout / input / overlay
           ↓
widgets / window / runtime
           ↓
application / platform integration
```

Native handles and unsafe FFI remain exclusively inside `src/platform/`.

The renderer-facing public vocabulary contains ordinary Rust values and opaque resource identifiers.

---

## 5. Application and reactive runtime

### 5.1 Proposed public application API

The following signatures are proposed contracts. They are intended for implementation and compilation during Phase 1.

```rust
pub trait Application: Sized + 'static {
    type Message: Send + 'static;

    fn new() -> (Self, Task<Self::Message>);

    fn update(
        &mut self,
        message: Self::Message,
    ) -> Task<Self::Message>;

    fn view(
        &self,
        window: WindowId,
    ) -> Element<'_, Self::Message>;

    fn subscription(&self) -> Subscription<Self::Message> {
        Subscription::none()
    }

    fn theme(&self, _window: WindowId) -> Theme {
        Theme::default_dark()
    }
}
```

```rust
pub fn run<A: Application>(
    settings: Settings,
) -> Result<(), Error>;
```

The application object is the application state. It remains on the UI thread and can safely contain ordinary UI-owned data.

A typical application should look like this:

```rust
use rusty_gui::prelude::*;

struct Counter {
    count: i64,
}

enum Message {
    Increment,
    Decrement,
}

impl Application for Counter {
    type Message = Message;

    fn new() -> (Self, Task<Message>) {
        (Self { count: 0 }, Task::none())
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Increment => self.count += 1,
            Message::Decrement => self.count -= 1,
        }

        Task::none()
    }

    fn view(&self, _: WindowId) -> Element<'_, Message> {
        column![
            text(self.count.to_string()),
            row![
                button("Decrease")
                    .on_press(|| Message::Decrement),
                button("Increase")
                    .primary()
                    .on_press(|| Message::Increment),
            ]
            .spacing(Space::S2),
        ]
        .spacing(Space::S4)
        .padding(Space::S5)
        .into()
    }
}
```

Using `Fn() -> Message` for repeated actions avoids imposing `Clone` on every application message.

### 5.2 Tasks

Represent tasks as owned descriptions of work.

```rust
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

pub type BoxFuture<T> =
    Pin<Box<dyn Future<Output = T> + Send + 'static>>;

pub struct Task<M> {
    pub(crate) jobs: Vec<Job<M>>,
}

pub(crate) enum Job<M> {
    Ready(M),
    Future(BoxFuture<M>),
    Blocking(Box<dyn FnOnce() -> M + Send + 'static>),
    After(Duration, M),
    Window(WindowCommand<M>),
    Clipboard(ClipboardCommand<M>),
    Operation(Operation<M>),
}
```

Required constructors and combinators:

```rust
impl<M: Send + 'static> Task<M> {
    pub fn none() -> Self;

    pub fn done(message: M) -> Self;

    pub fn perform<F, T>(
        future: F,
        map: impl FnOnce(T) -> M + Send + 'static,
    ) -> Self
    where
        F: Future<Output = T> + Send + 'static,
        T: Send + 'static;

    pub fn blocking(
        work: impl FnOnce() -> M + Send + 'static,
    ) -> Self;

    pub fn after(duration: Duration, message: M) -> Self;

    pub fn batch(
        tasks: impl IntoIterator<Item = Self>,
    ) -> Self;

    pub fn map<N: Send + 'static>(
        self,
        map: impl Fn(M) -> N + Send + Sync + 'static,
    ) -> Task<N>;

    pub fn abortable(self) -> (Self, AbortHandle);
}
```

Add sequential composition, streaming output and progress reporting after the initial executor is stable.

Every effect containing a completion callback must participate in message mapping, including window and clipboard effects.

### 5.3 Pure-std executor

Use a wake-driven executor built from:

- `std::future::Future`
- `std::task::{Context, Poll, Wake, Waker}`
- `std::sync::{Arc, Mutex, Condvar}`
- `std::collections::{VecDeque, BinaryHeap}`
- `std::thread`
- `std::time::{Duration, Instant}`

The standard library provides the safe `Wake` trait specifically for implementing `Arc`-backed wakeups. This avoids a custom unsafe `RawWaker` implementation. See [Rust Wake documentation](https://doc.rust-lang.org/std/task/trait.Wake.html).

```rust
struct Runnable {
    future: Mutex<Option<BoxFuture<()>>>,
    scheduler: Weak<ExecutorInner>,
    status: AtomicU8,
}

struct ExecutorInner {
    ready: Mutex<VecDeque<Arc<Runnable>>>,
    available: Condvar,
    stopping: AtomicBool,
}
```

Implement an explicit scheduling state machine:

```text
Idle ──wake──► Queued ──dequeue──► Polling
  ▲                                  │
  │                                  ├── Ready ──► Complete
  │                                  │
  └──────── Pending, no wake ────────┤
                                     │
             Queued ◄── Pending + wake
```

A wake occurring during polling must schedule a subsequent poll even if the current poll returns `Pending`.

Required invariants:

1. A future is never polled concurrently.
2. A completed future is never polled again.
3. No scheduler lock is held while polling application futures.
4. Wakeups are coalesced without being lost.
5. Cancellation releases pending futures and suppresses obsolete results.
6. Blocking operations run on a separate bounded worker pool.
7. Workers never invoke application `update` or native UI functions directly.

These follow the polling obligations documented by [Rust Future](https://doc.rust-lang.org/std/future/trait.Future.html).

### 5.4 Timers and mailbox

Use a timer thread with a deadline-ordered heap. A newly inserted earlier deadline wakes its condition variable.

```rust
struct TimerEntry {
    deadline: Instant,
    id: TimerId,
    generation: u64,
}
```

Keep timer payloads separately indexed by `TimerId`, allowing heap ordering without requiring message types to implement `Ord`.

The mailbox carries completed application messages and runtime notifications to the UI thread.

```rust
pub enum RuntimeEvent<M> {
    Message(M),
    Window(WindowId, WindowEvent),
    Wake,
    ExitRequested,
}
```

Coalesce native wake notifications using an atomic pending-wake flag. Drain the queue using a bounded time or message budget so a busy worker cannot starve keyboard and pointer events.

### 5.5 Subscriptions

```rust
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SubscriptionId(pub u64);

pub struct Subscription<M> {
    recipes: Vec<Recipe<M>>,
}

enum Recipe<M> {
    Every {
        id: SubscriptionId,
        interval: Duration,
        emit: Box<dyn Fn(Instant) -> M + Send + Sync>,
    },
    Events {
        id: SubscriptionId,
        filter: Box<
            dyn Fn(&WindowEvent) -> Option<M> + Send + Sync
        >,
    },
    Worker {
        id: SubscriptionId,
        start: Box<
            dyn FnOnce(Sender<M>, Cancellation)
                -> BoxFuture<()>
                + Send
        >,
    },
}
```

Public constructors should include:

```rust
Subscription::none()
Subscription::batch(...)
Subscription::every(...)
Subscription::events(...)
Subscription::keyboard(...)
Subscription::pointer(...)
Subscription::frames(...)
Subscription::worker(...)
Subscription::map(...)
```

After updating application state, reconcile the desired subscriptions against active identities.

| State | Runtime behavior |
|---|---|
| New identity | Start once |
| Existing identity with compatible configuration | Preserve running worker |
| Changed configuration | Restart with a new generation |
| Removed identity | Cancel and discard late output |
| Duplicate identity | Return a diagnostic |

A worker identity must include its meaningful configuration. Otherwise changing a timer interval or worker input could incorrectly retain stale behavior.

### 5.6 Async capability boundary

A Future executor supplies scheduling. Network readiness, TLS, file watching and platform-specific asynchronous I/O require additional implementations.

Initially provide:

- Timers.
- Application workers.
- Blocking file and network operations on worker threads.
- Event subscriptions.
- Cancellation.
- Runtime wakeups.

Add OS readiness adapters behind `src/platform/` when application requirements justify them. Keep the ordinary executor independent of native I/O mechanisms.

---

## 6. Declarative elements and persistent widget state

### 6.1 Element

```rust
pub struct Element<'a, M> {
    widget: Box<dyn Widget<M> + 'a>,
    key: Option<Key>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Integer(u64),
    Text(Arc<str>),
}
```

```rust
impl<'a, M: 'a> Element<'a, M> {
    pub fn new(
        widget: impl Widget<M> + 'a,
    ) -> Self;

    pub fn key(mut self, key: impl Into<Key>) -> Self;

    pub fn map<N: 'a>(
        self,
        map: impl Fn(M) -> N + 'a,
    ) -> Element<'a, N>;
}
```

The element can borrow text, slices and callbacks from the application's current state.

For example:

```rust
text(&self.username)
```

This should avoid allocating a new `String` solely to display existing application data.

### 6.2 Persistent tree

```rust
use std::any::{Any, TypeId};

pub struct Tree {
    id: WidgetId,
    key: Option<Key>,
    tag: TypeId,
    state: Box<dyn Any>,
    children: Vec<Tree>,
    dirty: Invalidation,
}
```

```rust
impl Tree {
    pub fn id(&self) -> WidgetId;

    pub fn state<T: 'static>(&self) -> Option<&T>;

    pub fn state_mut<T: 'static>(
        &mut self,
    ) -> Option<&mut T>;

    pub fn children(&self) -> &[Tree];

    pub fn children_mut(&mut self) -> &mut [Tree];

    pub fn parts_mut<T: 'static>(
        &mut self,
    ) -> Option<(&mut T, &mut [Tree])>;

    pub fn reconcile<M>(
        &mut self,
        element: &Element<'_, M>,
    ) -> Result<(), ReconcileError>;
}
```

The widget tag should be the `TypeId` of an owned state marker or dedicated widget marker. Borrowing widget descriptions themselves cannot generally satisfy `Any`'s `'static` requirement. See [Rust Any](https://doc.rust-lang.org/std/any/trait.Any.html).

Keep normal widget state free of type erasure internally. Erase only at the boundary between heterogeneous tree nodes.

### 6.3 New widget contract

```rust
pub trait Widget<M> {
    fn tag(&self) -> TypeId;

    fn state(&self) -> Box<dyn Any> {
        Box::new(())
    }

    fn children(&self) -> &[Element<'_, M>] {
        &[]
    }

    fn size(&self) -> Sizing;

    fn layout(
        &self,
        tree: &mut Tree,
        limits: Limits,
        ctx: &mut LayoutContext<'_>,
    ) -> Result<LayoutNode, LayoutError>;

    fn event(
        &self,
        tree: &mut Tree,
        layout: &LayoutNode,
        event: &Event,
        ctx: &mut EventContext<'_, M>,
    ) -> EventStatus;

    fn draw(
        &self,
        tree: &Tree,
        layout: &LayoutNode,
        ctx: &mut DrawContext<'_>,
    );

    fn operate(
        &self,
        _tree: &mut Tree,
        _layout: &LayoutNode,
        _operation: &mut dyn WidgetOperation,
    ) {
    }
}
```

`Widget<M>` must remain dyn-compatible. Avoid generic methods on the trait object, associated state types requiring heterogeneous specification, or callbacks that return references tied to temporary borrows. See [Rust trait object compatibility](https://doc.rust-lang.org/reference/items/traits.html).

Use `Element::map` through an adapter that maps emitted child messages into parent messages.

For initial implementation, let the runtime own normal child reconciliation and traversal. Provide explicit extension points for widgets with dynamically materialized content, portals and virtualized children.

### 6.4 Reconciliation algorithm

For each parent:

1. Verify uniqueness of explicit sibling keys.
2. Match keyed children by key.
3. Match unkeyed children by structural position.
4. Verify compatible widget tags.
5. Preserve matching state and IDs.
6. Construct fresh state for new or incompatible nodes.
7. Release focus, capture, composition and overlay ownership belonging to removed nodes.
8. Record layout and paint invalidation.

Expected behavior:

```text
Before                         After

Column                         Column
├── Input key=10               ├── Input key=30
├── Input key=20      →        ├── Input key=10
└── Input key=30               └── Input key=20
```

Input 20 retains its caret, selection and identity despite moving to a different position.

Unkeyed positional reconciliation is sufficient for static structures. Dynamic collections should expose ergonomic keyed builders.

### 6.5 Borrow-checker discipline

The most important implementation decision is to keep borrowed views out of permanently stored runtime structures.

```rust
struct Runtime<A: Application> {
    app: A,
    windows: WindowRegistry,
    executor: Executor,
    messages: VecDeque<A::Message>,
}
```

A conceptual event turn:

```rust
let mut emitted = Vec::new();

{
    let element = app.view(window_id);

    window.tree.reconcile(&element)?;

    dispatch(
        &element,
        &mut window.tree,
        &window.layout,
        event,
        &mut emitted,
    )?;
}

// The borrowed view has now been dropped.

for message in emitted {
    let task = app.update(message);
    executor.submit(task)?;
}
```

Store owned layout nodes, hitboxes, scenes, resource handles and widget state across turns.

Avoid:

- A runtime structure containing both `app` and an `Element` borrowing `app`.
- Extending lifetimes with `transmute`.
- Global `Rc<RefCell<Application>>` ownership.
- Holding mutable tree references while invoking application updates.
- Callback closures captured into long-lived scenes.

### 6.6 TextBox migration

Separate application content from internal behavior.

```rust
pub struct TextInput<'a, M> {
    value: &'a str,
    placeholder: Cow<'a, str>,
    on_input: Option<Box<dyn Fn(String) -> M + 'a>>,
    on_submit: Option<Box<dyn Fn() -> M + 'a>>,
    disabled: bool,
    error: bool,
}

pub struct TextInputState {
    editor: EditorState,
    hovered: bool,
    pressed: bool,
    scroll_x: f32,
}
```

Existing `TextBox` should remain a compatibility adapter owning an internal value until applications migrate.

The new controlled interface should support:

```rust
text_input("Email", &self.email)
    .on_input(Message::EmailChanged)
    .on_submit(|| Message::Submit)
    .invalid(self.email_invalid)
```

---

## 7. Input, focus, actions and cursors

GPUI provides useful reference points through its `insert_hitbox`, `captured_hitbox`, `focused` and `dispatch_action` APIs. See [GPUI Window](https://docs.rs/gpui/latest/gpui/struct.Window.html).

### 7.1 Event model

Expand the existing event types.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PointerId(pub u64);

pub enum PointerKind {
    Mouse,
    Touch,
    Pen,
}

pub enum Event {
    Pointer(PointerEvent),
    Wheel(WheelEvent),
    Key(KeyEvent),
    TextInput(String),
    Ime(ImeEvent),
    FocusGained,
    FocusLost,
    Action(ActionId),
    DragDrop(DragDropEvent),
    Resize(Size),
    Tick(FrameTime),
}
```

Pointer events should include:

- Logical position.
- Pointer identity.
- Kind.
- Button state.
- Active modifiers.
- Click count.
- Timestamp.
- Down, move, up, enter, leave and cancel phases.

Separate physical keys, logical keys and committed text. Printable-key handling cannot replace an IME-capable text input channel.

### 7.2 Hitboxes

```rust
pub struct Hitbox {
    pub widget: WidgetId,
    pub bounds: Rect,
    pub clip: ClipId,
    pub transform: TransformId,
    pub layer: LayerId,
    pub order: u32,
    pub cursor: CursorIcon,
    pub behavior: HitBehavior,
}

pub enum HitBehavior {
    Opaque,
    Translucent,
    Ignore,
}
```

Generate hitboxes during the same composition pass that produces geometry and accessibility metadata.

Hit testing should:

1. Reject hitboxes outside active clips.
2. Traverse visible layers from front to back.
3. Transform pointer coordinates into widget-local coordinates.
4. Respect interaction policy and disabled state.
5. Resolve the deepest appropriate target.

Use half-open edge ownership for adjacent hitboxes. Existing `Rect::contains` includes both right and bottom boundaries, so two adjoining controls can currently contain the same boundary point. See `src/geometry.rs:175–179`.

### 7.3 Pointer capture

```rust
pub struct CaptureManager {
    owners: HashMap<PointerId, WidgetId>,
}
```

```rust
impl CaptureManager {
    pub fn capture(
        &mut self,
        pointer: PointerId,
        widget: WidgetId,
    );

    pub fn release(&mut self, pointer: PointerId);

    pub fn owner(&self, pointer: PointerId) -> Option<WidgetId>;

    pub fn cancel_widget(&mut self, widget: WidgetId);
}
```

Essential use cases:

- Dragging a slider beyond its track.
- Extending a text selection outside the field.
- Resizing split panes.
- Dragging scrollbar thumbs.
- Drawing continuously on a canvas.

Automatically cancel capture on pointer cancellation, window deactivation, widget removal and window destruction.

### 7.4 Focus handling

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FocusHandle {
    pub window: WindowId,
    pub widget: WidgetId,
}

pub struct FocusManager {
    focused: Option<FocusHandle>,
    order: Vec<FocusHandle>,
    scopes: Vec<FocusScope>,
}
```

Provide:

```rust
focus.request(handle)
focus.clear()
focus.next()
focus.previous()
focus.push_scope(scope)
focus.pop_scope()
focus.restore()
```

Derive default Tab order from semantic document order. Skip disabled, hidden and inert controls. Preserve an explicit ordering override where necessary.

Modal dialogs should move focus inside themselves, contain Tab traversal, and restore the previous focus when dismissed.

Reference: [WAI-ARIA modal dialog pattern](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/).

### 7.5 Event context and action dispatch

```rust
pub enum EventStatus {
    Ignored,
    Handled,
    StopPropagation,
}

pub struct EventContext<'a, M> {
    pub window: WindowId,
    pub current: WidgetId,
    pub ui: UiContext<'a>,
    pub messages: &'a mut Vec<M>,
    pub requests: &'a mut Vec<UiRequest>,
}
```

```rust
impl<M> EventContext<'_, M> {
    pub fn publish(&mut self, message: M);

    pub fn request_focus(&mut self);

    pub fn capture_pointer(&mut self, id: PointerId);

    pub fn release_pointer(&mut self, id: PointerId);

    pub fn request_layout(&mut self);

    pub fn request_redraw(&mut self);

    pub fn set_cursor(&mut self, cursor: CursorIcon);
}
```

Queue UI requests during dispatch, then apply them after tree traversal. This avoids repeated mutable borrowing of the focus manager, capture manager and widget tree.

Use capture, target and bubble routing.

```text
Window → parent → target → parent → Window
```

Define semantic actions independently of key bindings.

```rust
pub enum StandardAction {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
    Redo,
    Submit,
    Cancel,
    FocusNext,
    FocusPrevious,
}
```

Applications should also register custom actions and contextual shortcuts.

### 7.5.1 Tab order, roving groups, traps and touch

- **Tab order.** `LayoutNode::with_tab_index(n)`: positive indices are visited first in ascending order, `0` follows document order, negative values are reachable only programmatically. `FocusManager` builds the order lazily and caches it until registration, scopes or groups change.
- **Roving groups.** `with_focus_group(GroupOrientation)` makes a node a toolbar / radio group / tab list: Tab visits one member (the last focused), arrows on the axis (plus Home/End) move within it. The host applies the arrows only when the focused widget did not capture them.
- **Traps.** `with_focus_trap()` confines Tab to the node's descendants; focus moves in when it appears and returns to the previous control when it disappears. `Dialog` additionally cycles its own buttons.
- **Key bindings and text.** A key consumed by a binding (matched or pending) swallows the platform's following `TextInput`, and is still delivered to subscriptions flagged `KeyHandling::ConsumedByBinding` (`Subscription::keyboard_with_handling`). `secondary-` in a keystroke means `cmd` on macOS and `ctrl` elsewhere.
- **Touch.** One recognizer, `platform/touch.rs`, serves phones, the web, the windows of a computer and an `ApplicationHost` without a window. What it acts on is a `Surface`. A raw `Event::Touch` is offered to the widgets first; one that takes it keeps the finger. Rows, columns and grids pass it on only to the child with the keyboard, so a control that is pulled names its place with `LayoutNode::with_grip` and gets the press at once, then every move and the release. Otherwise: tap → click on what the finger came down on, also when that moved meanwhile, or nothing when it is gone; repeated taps → `MultiClick`; hold → `LongPress`, else `ContextMenu`, or in text the word with handles; drag → `Scroll` with momentum, or `PointerMove` for a control that follows the finger, such as a slider; two fingers → `Magnify` / `Rotate`. On a view with `LayoutNode::with_view_gestures`, such as `Scene3d`, one finger moves the pointer whatever its shape, a second one takes over from it, and a page around neither scrolls nor zooms. A press that misses a small control goes to the nearest one inside a 44 px zone. A window of a computer has no pull past the end of a list and no magnifier, and throws nothing with `theme.motion.reduced`. A mouse, a pen, a key or another window ends what a finger does. Platforms: Windows `WM_POINTER*`; macOS has trackpad magnify / rotate / smart-magnify and scroll phases. Linux X11 asks for touch events with XInput 2.2 from a runtime-loaded `libXi`; without it a finger is the mouse that the server makes of it. Window managers follow only a mouse, so a window held by its title bar or an edge there follows the finger itself. `GestureRecognizer` is for hosts outside this crate.

### 7.6 Cursor negotiation

```rust
pub enum CursorIcon {
    Default,
    Pointer,
    Text,
    Crosshair,
    Grab,
    Grabbing,
    ResizeHorizontal,
    ResizeVertical,
    ResizeNwSe,
    ResizeNeSw,
    NotAllowed,
    Wait,
}
```

The capture owner has priority during an active drag. Otherwise use the topmost eligible hovered hitbox.

Perform the native cursor change once per resolved transition.

---

## 8. Layout engine and automatic probes

### 8.1 Sizing model

```rust
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Shrink,
    Fill,
    FillPortion(u16),
    Fixed(f32),
}

pub struct Sizing {
    pub width: Length,
    pub height: Length,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub min: Size,
    pub max: Size,
}
```

Provide checked constructors and operations:

```rust
impl Limits {
    pub fn new(min: Size, max: Size) -> Result<Self, LayoutError>;

    pub fn loose(max: Size) -> Self;

    pub fn tight(size: Size) -> Self;

    pub fn inset(self, padding: Insets) -> Self;

    pub fn resolve(
        self,
        sizing: Sizing,
        intrinsic: Size,
    ) -> Size;
}
```

Retain conversions from existing `Constraints`. Its current tight, loose and constrain helpers are useful starting points. See `src/geometry.rs:230–272`.

Reject invalid fixed lengths and zero fill portions at the builder or normalization boundary. Keep infinity internal to explicitly unbounded measurement axes.

### 8.2 Flex layout

Begin with a constraint-based row and column solver.

For a horizontal row:

1. Resolve padding and gaps.
2. Measure intrinsic and fixed-size children.
3. Calculate remaining available width.
4. Allocate remaining width by fill weights.
5. Clamp allocations against child minimums and maximums.
6. Redistribute residual space when children reach their limits.
7. Resolve cross-axis alignment and baseline.
8. Emit final child rectangles.

For example:

```text
Available width                    800
Horizontal padding                  32
Three inter-child gaps              24
Fixed child                        160
Intrinsic child                    104
Remaining                          480

FillPortion(1)                     160
FillPortion(2)                     320
```

Avoid rounding each allocation independently. Snap cumulative boundaries when converting to physical pixels so adjacent children share edges.

Support configurable wrapping, grow and shrink behavior after single-line flex is reliable.

### 8.3 Containers

| Container | Required behavior |
|---|---|
| `Row` | Horizontal flex, spacing, baseline alignment, wrapping |
| `Column` | Vertical flex, spacing and cross-axis alignment |
| `Container` | Padding, constraints, alignment, surface styling |
| `Stack` | Explicit overlapping layers and hit-test order |
| `Grid` | Fixed, intrinsic and fractional tracks, spans |
| `Scrollable` | Viewport clipping, offsets, wheel, drag and keyboard scroll |
| `Split` | Resizable panes with minimum constraints |
| `PaneGrid` | Recursive pane splitting, rearrangement and resizing |
| `Responsive` | Layout selected from available local bounds |
| `VirtualList` | Materialized visible range with stable item identities |
| `Table` | Shared column sizing, headers and scrollable rows |

### 8.4 Scrollable

```rust
pub struct ScrollState {
    pub offset: Point,
    pub viewport: Size,
    pub content: Size,
    pub dragging: Option<ScrollbarDrag>,
}
```

Scrollable content is measured with a bounded cross axis and an explicitly unbounded scroll axis.

Store:

- Logical content extent.
- Visible viewport.
- Current offset.
- Clip region.
- Translation between content and window coordinates.

Wheel events should expose remaining unconsumed delta to ancestor scrollables when a nested scrollable reaches its boundary.

Support a `scroll_to`, `scroll_by` and `ensure_visible` operation. Keyboard focus movement should automatically reveal its destination without animating the focus change.

### 8.5 LayoutNode evolution

Extend the existing node instead of creating independent geometry representations.

```rust
pub struct LayoutNode {
    pub id: WidgetId,
    pub label: String,
    pub role: WidgetRole,

    pub bounds: Rect,
    pub content_bounds: Option<Rect>,
    pub padding: Insets,

    pub clip: Option<Rect>,
    pub transform: Transform,
    pub overflow: OverflowPolicy,
    pub overlap: OverlapPolicy,

    pub interactive: bool,
    pub focusable: bool,
    pub hit_bounds: Option<Rect>,
    pub focus_bounds: Option<Rect>,

    pub contrast: Vec<ContrastSample>,
    pub children: Vec<LayoutNode>,
}
```

```rust
pub enum OverflowPolicy {
    Visible,
    Clip,
    Scroll,
}

pub enum OverlapPolicy {
    Disallow,
    Stack,
    Portal,
}
```

Preserve existing builders where possible.

### 8.6 Automatic geometry verification

Run `probe::audit_tree` against every completed composed screen in test and debug audit modes.

Expand checks to include:

- Actual effective hitboxes.
- Compact touch spacing.
- Focus ring clearance.
- Logical and visible bounds.
- Correct overlay anchoring.
- Text clipping.
- Baseline consistency.
- Disabled controls in Tab traversal.
- Duplicate widget keys and IDs.
- Invalid or nonfinite dimensions.
- Contrast after compositing transparent colors.
- Unreachable interactive controls.

Scrolling and stacking must have explicit policies. An offscreen list item inside a declared scroll region is legitimate, while an ordinary button spilling outside its container remains an error.

Avoid blanket exemptions for entire subtrees.

The current sibling audit is quadratic in the number of children. Introduce sweep-line or axis-sorted overlap checking for large sibling collections. See `src/probe.rs:157–175`.

---

## 9. Overlay and portal system

### 9.1 Ownership

Move the existing `LayerStack` representation into `overlay/stack.rs` and make it part of each window's persistent state.

```rust
pub struct Portal {
    pub owner: WidgetId,
    pub content: WidgetId,
    pub anchor: Rect,
    pub placement: Placement,
    pub policy: OverlayPolicy,
}

pub struct OverlayPolicy {
    pub modal: bool,
    pub passive: bool,
    pub dismiss_on_escape: bool,
    pub dismiss_on_outside: bool,
    pub consume_outside: bool,
    pub trap_focus: bool,
}
```

Maintain persistent overlay identity and state. Build borrowed overlay descriptions during the current view traversal.

Do not store borrowed elements in `LayerStack`.

### 9.2 Placement

```rust
pub enum Side {
    Top,
    Right,
    Bottom,
    Left,
}

pub enum Alignment {
    Start,
    Center,
    End,
}

pub struct Placement {
    pub side: Side,
    pub alignment: Alignment,
    pub gap: f32,
    pub flip: bool,
    pub shift: bool,
}
```

Placement algorithm:

1. Resolve the anchor in window coordinates.
2. Measure proposed overlay content.
3. Evaluate preferred and opposite sides.
4. Select the side with sufficient available space.
5. Shift along the cross axis to maintain viewport margins.
6. Constrain oversized content.
7. Add internal scrolling when needed.
8. Register final hitboxes, focus scope and dismissal rectangles.

Recompute when the anchor moves, its ancestor scrolls, the window changes scale or the viewport changes.

### 9.3 Event interception

Dispatch in this order:

```text
1. Active composition cancellation when applicable
2. Top interactive overlay
3. Modal interaction boundary
4. Pointer capture within the permitted scope
5. Target widget
6. Ancestor actions
7. Window/application shortcuts
```

Escape should inspect only the top interactive overlay.

A nondismissible modal must prevent Escape from closing an underlying dialog. An outside press on a nested menu should dismiss that menu without activating an underlying destructive button.

Passive tooltips should be excluded from dismissal depth and event interception.

### 9.4 Widgets enabled by this system

- Select / PickList.
- Editable ComboBox.
- Menus and nested submenus.
- Context menus.
- Tooltips.
- Popovers.
- Modal dialogs.
- Sheets.
- Autocomplete.
- Command palettes.
- Date and color pickers.

Implement keyboard behavior against the appropriate accessibility patterns, particularly the [WAI-ARIA combobox pattern](https://www.w3.org/WAI/ARIA/apg/patterns/combobox/) and [modal dialog pattern](https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/).

---

## 10. Scene and dual-renderer architecture

### 10.1 Scene representation

```rust
pub struct Scene {
    pub commands: Vec<DrawCommand>,
    pub clips: Vec<Clip>,
    pub transforms: Vec<Transform>,
    pub resources: FrameResources,
}

pub struct DrawCommand {
    pub primitive: Primitive,
    pub bounds: Rect,
    pub clip: ClipId,
    pub transform: TransformId,
    pub layer: LayerId,
    pub order: u32,
}

pub enum Primitive {
    Quad(Quad),
    Shadow(Shadow),
    TextRun(TextRun),
    Image(ImageInstance),
    Path(PathInstance),
    Mesh(MeshInstance),
    CustomCanvas(CanvasInstance),
}
```

```rust
pub struct Quad {
    pub bounds: Rect,
    pub radii: CornerRadii,
    pub fill: Color,
    pub border: Color,
    pub border_width: f32,
}

pub struct Shadow {
    pub bounds: Rect,
    pub radii: CornerRadii,
    pub offset: Point,
    pub blur_radius: f32,
    pub spread: f32,
    pub color: Color,
}
```

Large geometry, glyph runs and images should live in reusable immutable resources, referenced by IDs or `Arc` handles.

A scene must own everything necessary to replay it after the application view has been dropped.

### 10.2 Recording API

```rust
pub struct DrawContext<'a> {
    pub ui: UiContext<'a>,
    pub scene: &'a mut SceneBuilder,
    pub text: &'a mut TextSystem,
}
```

```rust
impl SceneBuilder {
    pub fn quad(&mut self, quad: Quad);

    pub fn shadow(&mut self, shadow: Shadow);

    pub fn text(&mut self, run: TextRun);

    pub fn image(&mut self, image: ImageInstance);

    pub fn mesh(&mut self, mesh: MeshInstance);

    pub fn with_clip<R>(
        &mut self,
        clip: Clip,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R;

    pub fn with_transform<R>(
        &mut self,
        transform: Transform,
        draw: impl FnOnce(&mut Self) -> R,
    ) -> R;

    pub fn finish(self) -> Scene;
}
```

Closure-scoped clipping avoids accidental unmatched push/pop operations.

Keep helper functions for focus rings and elevation shadows. Expand those helpers into ordinary scene primitives so both backends share geometry and theme interpretation.

### 10.3 Painter order and batching

Start with consecutive compatible commands.

```rust
pub struct BatchKey {
    pub pipeline: PipelineKind,
    pub clip: ClipId,
    pub texture: Option<TextureId>,
    pub blend: BlendMode,
}

pub struct Batch {
    pub key: BatchKey,
    pub range: Range<usize>,
}
```

Preserve painter order for overlapping translucent content.

A scene such as:

```text
Background quad
Shadow
Card quad
Text
Selection quad
Text
Tooltip shadow
Tooltip quad
Tooltip text
```

cannot be globally reordered by primitive type without changing the result.

Initially merge consecutive compatible primitives. Later permit reordering only when nonoverlap or other compositing invariants prove equivalence.

This combines the primitive-specialized GPUI approach with Makepad's recorded draw-list concept. See [Zed's rendering explanation](https://zed.dev/blog/videogame) and [Makepad draw-list implementation](https://raw.githubusercontent.com/makepad/makepad/main/platform/src/draw_list.rs).

### 10.4 Renderer contract

```rust
pub trait Renderer {
    type Surface;

    fn capabilities(&self) -> Capabilities;

    fn resize(
        &mut self,
        surface: &mut Self::Surface,
        size: PhysicalSize,
        scale_factor: f32,
    ) -> Result<(), RenderError>;

    fn render(
        &mut self,
        surface: &mut Self::Surface,
        scene: &Scene,
        damage: &Damage,
    ) -> Result<FrameStats, RenderError>;

    fn present(
        &mut self,
        surface: &mut Self::Surface,
    ) -> Result<(), RenderError>;
}
```

Use a statically selected backend or a platform-owned enum for runtime fallback.

```rust
enum MacRenderer {
    Metal(MetalRenderer),
    Software(CpuRenderer),
}
```

Surface ownership remains backend-specific. The widget layer never imports a Metal device or native window type.

---

## 11. CPU software renderer

### 11.1 Initial implementation

Move existing rasterization code behind `renderer/cpu/` with minimal algorithmic changes.

```rust
pub struct CpuRenderer {
    tiles: TileGrid,
    glyphs: CpuGlyphCache,
    stats: FrameStats,
}

pub struct CpuSurface {
    pub pixmap: Pixmap,
}
```

The first acceptance criterion is exact replay of existing rendering fixtures.

Existing drawing implementations are already available in `src/paint.rs:113–570`. The existing PNG path can be preserved through `src/png.rs:11–80`.

### 11.2 Tiling

Start with 64×64 physical pixel tiles as an experimental default.

For each frame:

1. Resolve scene bounds into physical coordinates.
2. Bin commands into intersecting tiles.
3. Identify dirty tiles.
4. Clear dirty tiles to their correct background.
5. Replay every relevant command in original order.
6. Preserve unaffected tiles.
7. Present or encode the resulting surface.

Use independent disjoint tile buffers or safe mutable slices for parallel rasterization. Avoid shared mutable pixel pointers outside the platform layer.

Benchmark tile dimensions before committing to a fixed size.

### 11.3 Damage tracking

```rust
pub enum Damage {
    None,
    Full,
    Regions(Vec<Rect>),
}
```

Track both previous and current visual extents.

```text
Damage = previous paint bounds ∪ current paint bounds
```

Inflate damage for:

- Anti-aliasing fringes.
- Focus rings.
- Shadows.
- Transforms.
- Stroke widths.

Moving a floating menu must restore everything previously behind that menu.

Dirty-region rendering remains an optimization. Full redraw must always be available as a correctness reference.

### 11.4 Color and alpha

The existing CPU compositor operates on straight-alpha RGBA data using `Color::blend_over`. See `src/color.rs:119–144` and `src/paint.rs:593–625`.

Define one explicit rendering contract for:

- Input color encoding.
- Coverage.
- Alpha representation.
- Compositing color space.
- Texture sampling.
- Output pixel format.

Initially preserve existing software output and reproduce it in the Metal backend. Any migration to linear-light composition should be an intentional, separately verified visual change.

### 11.5 Performance acceptance

Measure:

- Commands recorded.
- Commands culled.
- Dirty tiles.
- Rasterized pixels.
- Glyph cache hits and misses.
- Layout, recording and rasterization durations.
- Allocations and retained memory.

Require dirty and full redraws to produce identical CPU pixels across the same deterministic frame sequence.

---

## 12. Native Metal renderer

### 12.1 Architecture

Implement Metal directly under:

```text
src/platform/macos/metal/
```

Use thin system framework FFI:

```rust
#[link(name = "Metal", kind = "framework")]
unsafe extern "C" {
    fn MTLCreateSystemDefaultDevice() -> ObjcId;
}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}
```

Retain the existing AppKit window host and replace its presentation implementation incrementally.

Reference: [Apple CAMetalLayer](https://developer.apple.com/documentation/quartzcore/cametallayer).

### 12.2 Device and resources

```rust
struct MetalRenderer {
    device: Device,
    queue: CommandQueue,
    pipelines: Pipelines,
    frames: Vec<FrameResources>,
    glyph_atlas: GlyphAtlas,
    image_cache: TextureCache,
}

struct MetalSurface {
    layer: MetalLayer,
    drawable_size: PhysicalSize,
    scale_factor: f32,
}
```

Use a bounded number of in-flight frame resource sets, initially three. Reuse a set only after its GPU work has completed.

Apple documents the CPU/GPU resource synchronization problem and multiple-buffer approach in [Synchronizing CPU and GPU work](https://developer.apple.com/documentation/metal/synchronizing-cpu-and-gpu-work).

### 12.3 Shader pipelines

Implement four primary rendering pipelines first.

| Pipeline | GPU work |
|---|---|
| Quad | Instanced rectangle bounds, corner radii, fill and SDF borders |
| Shadow | Rounded-rectangle distance and blurred shadow coverage |
| Glyph | Instanced textured quads sampling a coverage atlas |
| Image | Instanced textured rectangles, tint, clipping and opacity |

Then add mesh and path pipelines.

Example instance layout:

```rust
#[repr(C, align(16))]
struct QuadInstance {
    bounds: [f32; 4],
    radii: [f32; 4],
    fill: [f32; 4],
    border: [f32; 4],
    parameters: [f32; 4],
}
```

Use explicit layout checks for `size_of`, `align_of` and field offsets. Corresponding MSL structs must have identical representations.

Draw a unit rectangle using generated vertices and per-instance data.

Apple's SDK declares instanced draws in `Metal.framework/Headers/MTLRenderCommandEncoder.h:704–711`.

Load bundled MSL source with `include_str!` and initially compile it through the native Metal API. The SDK supplies `newLibraryWithSource:options:error:` and render pipeline creation in `Metal.framework/Headers/MTLDevice.h:784–817`.

This avoids a build dependency or third-party shader compiler crate.

### 12.4 Glyph atlas

```rust
pub struct GlyphKey {
    pub face: FaceId,
    pub glyph: u16,
    pub physical_size: u32,
    pub weight: FontWeight,
    pub subpixel_bin: u8,
}

pub struct AtlasEntry {
    pub page: AtlasPageId,
    pub region: PixelRect,
    pub generation: u32,
}
```

Reuse the existing analytical TrueType rasterizer to create coverage bitmaps, then upload missing glyphs to an `R8Unorm` atlas.

Implement:

- Bounded atlas memory.
- Multiple pages.
- Padding around glyphs to prevent texture bleeding.
- Frame-safe eviction.
- Generation checks for stale entries.
- Dirty-region uploads.
- Separate image and glyph resources.

CPU and GPU should consume the same shaped runs and glyph positioning data.

### 12.5 Native FFI requirements

The current Objective-C helpers use typed function pointer casts around `objc_msgSend`. See `src/platform/macos.rs:121–194`.

Extend this carefully:

- Centralize Objective-C method signatures.
- Audit architecture-specific structure returns.
- Match native `BOOL`, `NSInteger`, `NSUInteger`, `CGFloat` and `NSRange` representations.
- Use `#[repr(C)]` for ABI structures.
- Wrap retained objects in owned types with `Drop`.
- Scope autorelease pools.
- Keep AppKit objects on the permitted thread.
- Prevent Rust panics from crossing native callback boundaries.
- Handle null objects and native errors explicitly.
- Avoid holding `RefCell` mutable borrows across reentrant native calls.
- Document every unsafe operation and its lifetime assumptions.

The Apple SDK's `objc/message.h:48–59,110–121` explicitly requires appropriate function pointer casts and indicates that `objc_msgSend_stret` is unavailable on ARM64.

### 12.6 Fallback behavior

Use CPU rendering when:

- No Metal device is available.
- Pipeline creation fails.
- A required GPU capability is unavailable.
- The user explicitly selects software rendering.

A temporarily unavailable drawable should skip or defer the frame. Avoid permanently disabling the GPU for a transient drawable shortage.

The installed `CAMetalLayer.h:93–102,147–149` documents drawable sizing and nullable drawable acquisition.

### 12.7 Performance goals

These are proposed acceptance targets, not measurements of the existing implementation.

| Metric | Initial target |
|---|---|
| Idle application | No continuous redraw |
| 60 Hz frame | Below 16.67 ms total frame budget |
| 120 Hz frame | Below 8.33 ms total frame budget |
| Static scene | No repeated glyph rasterization |
| Repeated compatible quads | Instanced batches |
| Resizing | No unbounded resource growth |
| Large scrolling list | Work proportional to visible content |
| Cache growth | Explicit configurable memory limits |

GPUI's primitive-specific rendering rationale and 120 Hz frame budget are described in [Zed's rendering article](https://zed.dev/blog/videogame).

---

## 13. Shared text, editing, clipboard and IME

### 13.1 Text subsystem layering

```text
Font discovery and parsing
          ↓
Unicode segmentation and shaping
          ↓
Paragraph and line layout
          ↓
Glyph runs and caret positions
          ↓
Selection, editing and history
          ↓
Text / TextInput / TextEditor
          ↓
CPU rasterizer / Metal atlas
```

### 13.2 Shared text layout

```rust
pub struct TextLayout {
    pub size: Size,
    pub lines: Vec<Line>,
    pub glyphs: Vec<PositionedGlyph>,
    pub clusters: Vec<Cluster>,
}

pub struct Line {
    pub bytes: Range<usize>,
    pub baseline: f32,
    pub bounds: Rect,
    pub glyphs: Range<usize>,
}

pub struct Cluster {
    pub bytes: Range<usize>,
    pub glyphs: Range<usize>,
    pub bounds: Rect,
}
```

```rust
impl TextLayout {
    pub fn hit_test(&self, point: Point) -> TextPosition;

    pub fn caret_rect(&self, position: TextPosition) -> Rect;

    pub fn selection_rects(
        &self,
        selection: Selection,
    ) -> Vec<Rect>;
}
```

The same data must determine:

- Measured size.
- Glyph positions.
- Caret positions.
- Selection geometry.
- Click hit testing.
- IME candidate positioning.
- Scroll-to-caret behavior.

This removes the long-term risk of independently calculating metrics in the separate measurement, hit-testing and drawing loops currently present in `src/font.rs:117–251`.

### 13.3 Unicode

Use UTF-8 byte offsets internally, validated against the relevant editing boundaries.

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextPosition {
    pub byte: usize,
    pub affinity: Affinity,
}

#[derive(Clone, Copy, Debug)]
pub struct Selection {
    pub anchor: TextPosition,
    pub head: TextPosition,
}
```

Preserve direction so Shift navigation behaves correctly.

Implement the following incrementally:

1. UTF-8-safe storage and editing.
2. Extended grapheme cluster boundaries.
3. Word boundaries.
4. Line-break opportunities.
5. Bidirectional ordering.
6. Font fallback and contextual shaping.
7. Advanced OpenType features.

Primary specifications:

- [Unicode UAX #29 — Text Segmentation](https://www.unicode.org/reports/tr29/)
- [Unicode UAX #14 — Line Breaking](https://www.unicode.org/reports/tr14/)
- [Unicode UAX #9 — Bidirectional Algorithm](https://www.unicode.org/reports/tr9/)
- [OpenType Layout specification](https://learn.microsoft.com/en-us/typography/opentype/spec/chapter2)

Use versioned Unicode data and conformance fixtures with appropriate redistribution notices. Implement the algorithms in-house.

Full multilingual shaping is one of the largest engineering commitments under Rule 0. Done are the order of mixed directions (`src/text/bidi.rs`, checked against the test files of Unicode) and Hebrew, Arabic and the scripts related to them (`src/shaping.rs`, with `GSUB` and `GPOS`). The tables they need are made by `scripts/unicode-tables.py`. The scripts of India and Southeast Asia, whose letters change places inside a syllable, still need their own rules.

### 13.4 Editing model

```rust
pub struct EditorState {
    pub selection: Selection,
    pub preferred_x: Option<f32>,
    pub composition: Option<Composition>,
    pub history: History,
}

pub enum Edit {
    Insert(String),
    Replace(Range<usize>, String),
    DeleteBackward,
    DeleteForward,
    Move(Movement),
    Extend(Movement),
    SelectAll,
    Undo,
    Redo,
}
```

```rust
pub struct TextBuffer {
    text: String,
    revision: u64,
}
```

Start with `String` and a line index. Move large-document editing to an in-house piece table or rope only when benchmarks establish the need.

Support:

- Single and multiline modes.
- Shift selection.
- Primary-modifier shortcuts.
- Word navigation.
- Double-click word selection.
- Triple-click line selection.
- Drag selection with edge autoscroll. A selection follows the pointer once it is 3 px from its press, so text that moves under a press that rests is not marked. A finger is not held back.
- Select all.
- Cut, copy and paste.
- Undo and redo.
- Home and End.
- Page Up and Page Down.
- Persistent preferred horizontal position during vertical navigation.
- Selection replacement.
- Composition-aware editing.

Undo history should store edit transactions containing removed text, inserted text and selection before and after. Coalesce ordinary typing while preserving separate paste, deletion and IME transactions.

### 13.5 Clipboard

```rust
pub trait Clipboard {
    fn read_text(&mut self)
        -> Result<Option<String>, ClipboardError>;

    fn write_text(
        &mut self,
        text: &str,
    ) -> Result<(), ClipboardError>;
}

#[derive(Default)]
pub struct MemoryClipboard {
    text: Option<String>,
}
```

Provide an in-memory implementation for deterministic tests and an AppKit implementation using `NSPasteboard`.

The installed native declarations appear in `AppKit.framework/Headers/NSPasteboard.h:159,172–178,233–239`. See also [Apple NSPasteboard](https://developer.apple.com/documentation/appkit/nspasteboard).

Widget operations should issue runtime clipboard requests. Native calls remain within platform code.

### 13.6 IME

```rust
pub enum ImeEvent {
    Start,
    Preedit {
        text: String,
        selection: Option<Range<usize>>,
        replacement: Option<Range<usize>>,
    },
    Commit {
        text: String,
        replacement: Option<Range<usize>>,
    },
    End,
    Cancel,
}
```

On macOS, implement the `NSTextInputClient` protocol, including:

- `insertText:replacementRange:`
- `setMarkedText:selectedRange:replacementRange:`
- `unmarkText`
- `selectedRange`
- `markedRange`
- `hasMarkedText`
- `attributedSubstringForProposedRange:actualRange:`
- `firstRectForCharacterRange:actualRange:`
- `characterIndexForPoint:`
- Command interpretation.

See the installed `AppKit.framework/Headers/NSTextInputClient.h:37–77` and [Apple NSTextInputClient documentation](https://developer.apple.com/documentation/appkit/nstextinputclient).

AppKit strings expose UTF-16 code units. Convert native ranges explicitly to validated UTF-8 offsets. See [Apple NSString](https://developer.apple.com/documentation/foundation/nsstring).

Replace the current manual printable-character forwarding path when native text interpretation is active. Otherwise committed text can be inserted twice. The existing forwarding code is in `src/platform/macos.rs:375–420`.

---

## 14. Retained vector canvas and custom graphics

The current `Canvas` is a CPU drawing surface. Introduce a separate application-facing canvas widget with a retained state and reusable geometry.

Use `widgets::Canvas` or `canvas::Canvas` for the new public widget, preserving the legacy `paint::Canvas` compatibility path.

### 14.1 Program API

```rust
pub trait CanvasProgram<M> {
    type State: Default + 'static;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        bounds: Rect,
        ctx: &mut CanvasEventContext<'_, M>,
    ) -> EventStatus;

    fn draw(
        &self,
        state: &Self::State,
        frame: &mut Frame,
        theme: &Theme,
        bounds: Rect,
    );

    fn cursor(
        &self,
        _state: &Self::State,
        _point: Point,
    ) -> CursorIcon {
        CursorIcon::Default
    }
}
```

### 14.2 Vector commands

```rust
pub enum PathCommand {
    MoveTo(Point),
    LineTo(Point),
    QuadTo(Point, Point),
    CubicTo(Point, Point, Point),
    Close,
}

pub struct Path {
    commands: Vec<PathCommand>,
}

pub enum FillRule {
    NonZero,
    EvenOdd,
}

pub struct Stroke {
    pub width: f32,
    pub color: Color,
    pub join: LineJoin,
    pub cap: LineCap,
}
```

```rust
impl Frame {
    pub fn fill(&mut self, path: &Path, fill: Fill);

    pub fn stroke(&mut self, path: &Path, stroke: Stroke);

    pub fn text(&mut self, text: CanvasText);

    pub fn image(&mut self, image: ImageInstance);

    pub fn translate(&mut self, delta: Point);

    pub fn rotate(&mut self, radians: f32);

    pub fn scale(&mut self, factor: f32);
}
```

Implement path flattening, winding-rule filling, stroke expansion, gradients and triangle meshes independently of either renderer.

### 14.3 Caching

```rust
pub struct GeometryCache {
    revision: u64,
    key: Option<CacheKey>,
    geometry: Option<Arc<Geometry>>,
}
```

Cache invalidation should account for:

- Logical size.
- Scale factor when rasterization depends on it.
- Theme revision.
- Content revision.
- Relevant font and image revisions.

A chart should be able to reuse thousands of cached path segments while redrawing only a hover crosshair.

Proposed demos:

- Interactive line chart.
- Pan-and-zoom graph.
- Freehand drawing application.
- Bézier curve editor.
- Vector clock.
- Node graph editor.

---

## 15. Multi-window host and frame scheduling

### 15.1 Per-window state

```rust
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub u64);

pub struct WindowState {
    pub id: WindowId,
    pub theme: Theme,
    pub scale_factor: f32,
    pub viewport: Rect,
    pub compact: bool,

    pub tree: Tree,
    pub layout: LayoutNode,
    pub scene: Scene,

    pub focus: FocusManager,
    pub capture: CaptureManager,
    pub layers: LayerStack,
    pub hitboxes: HitTestIndex,

    pub invalidation: Invalidation,
    pub frame: FrameState,
}

pub struct WindowRegistry {
    windows: HashMap<WindowId, WindowState>,
}
```

Keep native window pointers in a separate platform-owned mapping.

```text
Native window/view
        ↓
    WindowId
        ↓
 WindowRegistry
        ↓
 Application view(window_id)
```

Replace the single `LIVE_STATE` slot in `src/platform/macos.rs:101–103` with a main-thread host registry and explicit callback routing.

### 15.2 Window commands

```rust
pub enum WindowCommand<M> {
    Open {
        settings: WindowSettings,
        complete: Box<
            dyn FnOnce(Result<WindowId, WindowError>) -> M
                + Send
        >,
    },
    Close(WindowId),
    Resize(WindowId, Size),
    SetTitle(WindowId, String),
    Focus(WindowId),
    RequestRedraw(WindowId),
    SetFullscreen(WindowId, bool),
}
```

Add window position queries, screenshots, visibility, minimization, maximizing, drag-resize and close-request interception afterward.

### 15.3 Invalidation

```rust
#[derive(Default, Clone, Copy)]
pub struct Invalidation {
    pub view: bool,
    pub layout: bool,
    pub paint: bool,
    pub hit_test: bool,
    pub accessibility: bool,
}
```

| Change | Required work |
|---|---|
| Hover color | Paint |
| Caret blink | Local paint |
| Character insertion | Text layout and paint |
| Viewport resize | Layout, hit testing and paint |
| Scroll offset | Transform, hit testing and paint |
| Theme change | Paint and any affected measurements |
| Child insertion/removal | Reconciliation and layout |
| Modal appearance | Overlay layout, interaction and paint |

Keep the first version conservative. Rebuilding more data is acceptable until invalidation correctness tests exist.

### 15.4 Frame scheduling

Use a demand-driven frame scheduler.

```rust
pub enum RedrawRequest {
    None,
    NextFrame,
    At(Instant),
}
```

A window should request frames only when:

- Its content changes.
- An animation is active.
- A scheduled caret blink is due.
- A subscription explicitly requests frame events.
- The operating system requests redraw.
- Its surface or scale changes.

On modern macOS, prefer `NSView.displayLink(target:selector:)` where available. Use CVDisplayLink as a compatibility implementation for older deployments.

This recommendation is based on the Apple SDK:

- `AppKit.framework/Headers/NSView.h:655–662` marks the view display link available from macOS 14.
- `CoreVideo.framework/Headers/CVDisplayLink.h:51–99` marks the older API deprecated beginning with macOS 15 and directs callers to the AppKit display-link APIs.

Reference: [Apple NSView display link](https://developer.apple.com/documentation/appkit/nsview/displaylink(target:selector:)).

A display-link callback should signal a pending frame to the main thread. It should never mutate widget state directly from a display callback thread.

### 15.5 Animation discipline

Retain the existing motion curve implementations in `src/theme.rs:385–423`.

```rust
pub struct Transition<T> {
    pub from: T,
    pub to: T,
    pub start: Instant,
    pub duration: Duration,
    pub easing: Easing,
}
```

Enforce:

- 120 ms fast.
- 180 ms normal.
- 240 ms slow.
- No overshoot.
- Immediate keyboard and caret movement.
- Immediate text selection.
- Immediate reduced-motion state changes.
- No ambient redraw loops under reduced motion.

These are project requirements in `docs/UI-DESIGN.md:70–81` and `AGENTS.md:49–56`.

---

## 16. Accessibility and design-system infrastructure

The existing geometry probes provide a strong foundation for accessibility verification. Native assistive technology integration requires a separate semantic representation.

```rust
pub struct AccessibilityNode {
    pub id: WidgetId,
    pub role: AccessibilityRole,
    pub name: String,
    pub value: Option<String>,
    pub bounds: Rect,
    pub enabled: bool,
    pub focused: bool,
    pub selected: bool,
    pub actions: Vec<AccessibilityAction>,
    pub children: Vec<WidgetId>,
}
```

Derive semantic information alongside layout and reconcile it by widget ID.

Platform adapters should eventually expose this tree through native accessibility mechanisms, beginning with macOS.

### Design constraints throughout the architecture

| Requirement | Enforcement point |
|---|---|
| Semantic colors | Theme-based widget style resolution |
| 12-step OKLCH | Theme generation and existing contrast tests |
| Accent restrictions | Semantic component styles and gallery review |
| Nested radii | Shared geometry helpers |
| 24px / 44px targets | Hitbox generation and probes |
| 8px compact separation | Touch-gap token and sibling probe |
| 12px content text | Text style and typography probe |
| 4.5:1 text contrast | Effective background contrast samples |
| 3:1 UI indicators | Indicator and focus samples |
| 2px ring at 2px offset | Shared focus primitive and clearance probes |
| No bounce | Motion sampling tests |
| Reduced motion | Runtime scheduler and transitions |
| Pointer/keyboard parity | Shared event-action tests |

Evidence: `docs/UI-DESIGN.md:5–81`, `docs/UI-CHECKLIST.md:5–34`, `tests/theme_contrast.rs:35–71`.

The current `Theme::check_contrast` verifies a fixed list of 15 token combinations. Extend the validation to actual combinations emitted by composed widgets, including overlays, selected text, error icons and translucent backgrounds. See `src/theme.rs:602–635`.

---

## 17. Phased implementation roadmap

Each phase should produce an independently testable increment. The project remains usable throughout the migration.

### Phase 1 — Foundation and compatibility contracts

**Goal:** establish safe module boundaries and a trustworthy baseline.

Files:

```text
src/lib.rs
src/core/*
src/widget/mod.rs
src/layout/mod.rs
src/probe/mod.rs
src/error.rs
tests/zero_deps.rs
tests/core_engine.rs
```

Work:

- Resolve declared Rust compatibility.
- Strengthen Rule 0 enforcement.
- Correct overlay dismissal edge cases.
- Resolve the compact spacing conflict.
- Establish shared ID, invalidation and error types.
- Preserve existing root exports.
- Define the new interfaces without removing existing widgets.

Acceptance:

- Existing tests remain green.
- Minimum-supported Rust toolchain check.
- Nondismissible top modal regression test.
- Passive tooltip dismissal regression test.
- Dependency subtable regression test.
- Existing preview and TextBox screenshots remain visually equivalent.

Demos: `preview`, `textbox`.

---

### Phase 2 — Scene recording and CPU replay

**Goal:** remove direct pixel access from the new widget API.

Files:

```text
src/scene/*
src/renderer/backend.rs
src/renderer/cpu/*
src/paint.rs
tests/scene.rs
tests/cpu_renderer.rs
examples/scene.rs
```

Work:

- Implement ordered primitives.
- Record nested clips and transforms.
- Replay through existing CPU rasterization.
- Add resource references and frame statistics.
- Maintain the legacy drawing facade.

Acceptance:

- Primitive fixtures match the existing CPU output.
- Nested clipping does not leak.
- Transparent painter order is preserved.
- Empty scenes and zero-area geometry behave safely.
- Replaying an owned scene after dropping its view succeeds.

Demo: primitive gallery with rounded rectangles, shadows, borders, clips, text and overlapping transparency.

**Parallelizable with Phase 3 and the executor portion of Phase 4.**

---

### Phase 3 — Declarative Element and persistent Tree

**Goal:** make UI descriptions disposable while preserving user interaction state.

Files:

```text
src/core/element.rs
src/widget/tree.rs
src/widget/state.rs
src/widget/reconcile.rs
src/widget/legacy.rs
tests/widget_tree.rs
examples/keyed_fields.rs
```

Work:

- Implement `Element<'a, M>`.
- Implement state tags and checked downcasts.
- Add structural and keyed reconciliation.
- Add state cleanup notifications.
- Support borrowed properties and message mapping.

Acceptance:

- Rebuilding a view preserves caret and scroll state.
- Reordering keyed inputs preserves the correct identity.
- Removing a focused widget releases focus.
- Incompatible replacement creates fresh state.
- Duplicate keys produce diagnostics.
- Borrowed string values compile without cloning into persistent state.

Demo: reorderable list of editable fields.

---

### Phase 4 — Application, tasks and subscriptions

**Goal:** provide a functional reactive application.

Files:

```text
src/application.rs
src/runtime/*
src/window/id.rs
tests/runtime.rs
tests/executor.rs
tests/subscriptions.rs
examples/counter.rs
examples/tasks.rs
```

Work:

- Application trait and message loop.
- Wake-driven executor.
- Blocking worker pool.
- Timer heap.
- Runtime mailbox.
- Subscription reconciliation.
- Fake clock and deterministic runtime.

Acceptance:

- A counter rebuilds declaratively.
- Futures waking during polling complete.
- Completed futures are never repolled.
- Cancellation drops pending futures.
- Repeated view updates do not duplicate subscriptions.
- Changing timer configuration restarts the correct source.
- Worker completion wakes an otherwise idle host.
- Idle execution parks without busy polling.

Demos: counter, background job progress and cancellable timer.

**Dependencies:** Phase 1 contracts. Full UI integration requires Phases 2–3.

---

### Phase 5 — Layout and composition

**Goal:** replace hand-authored showcase geometry with reusable containers.

Files:

```text
src/layout/*
src/widgets/row.rs
src/widgets/column.rs
src/widgets/container.rs
src/widgets/stack.rs
src/widgets/grid.rs
src/widgets/responsive.rs
src/probe/*
tests/flex.rs
tests/grid.rs
tests/composed_probes.rs
examples/layout.rs
```

Acceptance:

- Fill portions distribute correctly.
- Fixed and intrinsic sizes are respected.
- Nested padding and radii remain concentric.
- Flex overflow behavior is explicit.
- Unbounded axes produce finite final geometry.
- Responsive breakpoints rebuild appropriate content.
- Intentional stacks pass.
- Accidental overlap still fails.
- Every composed layout passes the four theme/viewport combinations.

Demo: responsive settings screen with nested cards, columns and a grid.

---

### Phase 6 — Input routing, focus and actions

**Goal:** centralize interaction behavior.

Files:

```text
src/event.rs
src/input/*
src/core/context.rs
src/core/operation.rs
tests/focus.rs
tests/hit_test.rs
tests/pointer_capture.rs
tests/actions.rs
examples/interaction.rs
```

Acceptance:

- Tab and Shift+Tab traversal.
- Disabled controls skipped.
- Focus removed when its widget disappears.
- Overlapping hitboxes select the appropriate target.
- Pointer capture survives leaving bounds.
- Deactivation cancels active capture.
- Cursor changes follow hover and drag ownership.
- Nested action handlers obey propagation policy.
- PointerDown feedback is immediate.

Demo: keyboard-navigable form with buttons, sliders and draggable panes.

**Parallelizable with Phase 5 once layout metadata contracts are frozen.**

---

### Phase 7 — Scrollables, split panes and virtualization

**Goal:** support large, real application layouts.

Files:

```text
src/layout/scroll.rs
src/layout/split.rs
src/widgets/scrollable.rs
src/widgets/split.rs
src/widgets/pane_grid.rs
src/widgets/virtual_list.rs
tests/scrollable.rs
tests/virtual_list.rs
tests/split.rs
examples/workspace.rs
```

Acceptance:

- Nested wheel propagation.
- Scrollbar capture.
- Keyboard scrolling.
- Focused content becomes visible.
- Split panes respect minimum sizes.
- Scrolled hit testing matches painted content.
- A 100,000-row logical list materializes only its visible range and overscan.
- Offscreen content avoids unnecessary draw commands.

Demo: three-pane workspace with a virtualized list.

---

### Phase 8 — Overlays and popup widgets

**Goal:** implement a unified overlay system.

Files:

```text
src/overlay/*
src/widgets/pick_list.rs
src/widgets/menu.rs
src/widgets/context_menu.rs
src/widgets/tooltip.rs
src/widgets/popover.rs
src/widgets/dialog.rs
tests/overlay.rs
tests/dialog.rs
tests/pick_list.rs
examples/overlays.rs
```

Acceptance:

- Placement flips near viewport edges.
- Alignment shifts correctly.
- Anchors follow scrolling.
- Escape dismisses exactly one eligible top layer.
- Passive layers preserve click behavior.
- A modal blocks unrelated background actions.
- Tab is contained within modal scope.
- Focus restores after dismissal.
- Nested popup presses do not activate underlying controls.

Demo: modal containing a Select, a nested menu, a tooltip and a context menu.

---

### Phase 9 — Text layout, selection, editing and clipboard

**Goal:** consolidate text behavior into one reusable implementation.

Files:

```text
src/text/*
src/font.rs
src/ttf.rs
src/clipboard/*
src/widgets/textbox.rs
src/widgets/text_editor.rs
src/widgets/rich_text.rs
tests/text_layout.rs
tests/selection.rs
tests/editor.rs
tests/clipboard.rs
examples/editor.rs
```

Acceptance:

- Existing TextBox behavior remains covered.
- Multiline wrapping follows measured geometry.
- Click positions and caret geometry agree.
- Combining sequences and emoji are edited safely.
- Double and triple clicks select appropriate ranges.
- Reversed selections behave correctly.
- Undo and redo restore content and selection.
- Clipboard replacement is deterministic through the memory backend.
- Long documents scroll and select correctly.
- Malformed font input fails safely.

Demo: a multiline editor with selection, undo/redo and a single-line search field.

**Parallelizable:** segmentation, text storage, history, font caching and clipboard abstractions can start after Phase 1.

---

### Phase 10 — Native macOS runtime, multi-window and IME

**Goal:** connect the shared engine to a production-capable native host.

Files:

```text
src/window/*
src/platform/macos/objc.rs
src/platform/macos/app.rs
src/platform/macos/window.rs
src/platform/macos/view.rs
src/platform/macos/events.rs
src/platform/macos/ime.rs
src/platform/macos/clipboard.rs
src/platform/macos/cursor.rs
src/platform/macos/display_link.rs
src/platform/macos/coregraphics.rs
tests/window_registry.rs
tests/ime.rs
examples/multi_window.rs
```

Acceptance:

- Two independently focused windows.
- Per-window themes and scales.
- Window opening and closing through tasks.
- Pointer, tracking, scroll and keyboard forwarding.
- Native clipboard interoperability.
- IME preedit, commit, cancellation and replacement ranges.
- Candidate placement follows caret and scrolling.
- No duplicate printable input.
- Closing a window releases all associated resources.
- Idle windows stop requesting frames.

Demo: two-window document editor with independently themed windows.

Native IME and clipboard acceptance requires real macOS interaction.

---

### Phase 11 — Vector paths and retained Canvas

**Goal:** support custom drawing and application-specific interactive graphics.

Files:

```text
src/graphics/*
src/widgets/canvas.rs
src/renderer/cpu/path.rs
tests/path.rs
tests/canvas.rs
tests/geometry_cache.rs
examples/drawing.rs
examples/chart.rs
```

Acceptance:

- Quadratic and cubic paths.
- Nonzero and even-odd filling.
- Stroke joins and caps.
- Transform and clipping correctness.
- Geometry reuse across unchanged frames.
- Scale and theme cache invalidation.
- Continuous captured drawing beyond bounds.

Demos: interactive drawing surface and cached chart.

---

### Phase 12 — Damage tracking and CPU optimization

**Goal:** make software rendering scalable and measurable.

Files:

```text
src/scene/damage.rs
src/scene/batch.rs
src/renderer/cpu/tile.rs
src/renderer/stats.rs
tests/damage.rs
tests/render_equivalence.rs
examples/render_stress.rs
```

Acceptance:

- Dirty replay equals full replay byte-for-byte.
- Moving shadows leave no residual pixels.
- Removing overlays restores the underlying content.
- Unchanged frames perform no rasterization.
- Tile boundaries are visually invisible.
- Memory usage remains bounded during long scrolling and resizing sessions.

Demo: scrolling and animated stress gallery with frame statistics.

---

### Phase 13 — Metal renderer

**Goal:** render the same scene through native GPU acceleration.

Files:

```text
src/platform/macos/metal/*
src/renderer/atlas.rs
tests/instance_layout.rs
tests/atlas.rs
tests/render_parity.rs
examples/metal_gallery.rs
examples/gpu_stress.rs
```

Implement in this order:

1. Device and drawable acquisition.
2. Clear and solid quad.
3. Rounded quad and border.
4. Layering and scissors.
5. Instanced batches.
6. Glyph atlas.
7. Shadows and images.
8. Mesh and canvas.
9. In-flight resource management.
10. CPU fallback and diagnostics.

Acceptance:

- CPU and Metal render equivalent scenes.
- Exact equality for solid interior pixels.
- Documented tolerances for analytical edge differences.
- Correct alpha compositing and clipping.
- Responsive scale changes.
- Atlas eviction cannot invalidate submitted GPU frames.
- No persistent resource growth.
- Measured 60 Hz and 120 Hz workloads on appropriate hardware.

Device setup and shader development can begin once Phase 2 freezes scene contracts. Full integration depends on native window infrastructure.

---

### Phase 14 — Complete widget catalog

**Goal:** close ordinary application widget gaps.

Implement and verify:

| Group | Widgets |
|---|---|
| Content | Text, rich text, image, rule, space, SVG |
| Actions | Button, icon button, checkbox, radio, toggle |
| Values | Horizontal and vertical sliders, progress indicators |
| Input | TextInput, TextEditor, PickList, ComboBox |
| Layout | Row, Column, Container, Stack, Grid, Responsive |
| Data | Table, virtualized list, tree view |
| Workspace | Split, PaneGrid, draggable tabs |
| Overlays | Dialog, tooltip, popup, menus, context menus |
| Interaction | MouseArea, visibility sensor, drag-and-drop |
| Advanced | Canvas, custom shader surface, lazy content |
| Optional content | Markdown, QR codes, syntax highlighting |

Every widget gets its own behavior tests, geometry matrix and visual example.

---

### Phase 15 — Additional operating systems

**Goal:** expand native application support while preserving the same shared engine.

Recommended implementation order:

1. Linux X11 software presentation.
2. Windows Win32 software presentation.
3. Linux Wayland integration.
4. Native clipboard, cursors, IME and accessibility on each platform.
5. Additional GPU backends according to measured demand.

Files:

```text
src/platform/linux/*
src/platform/windows/*
src/platform/linux/vulkan/*
src/platform/windows/dx12/*
```

Require identical logical event traces and composed probe outcomes across environments, allowing legitimate differences in system font availability and native presentation.

Direct X11 and Wayland support need explicit decisions about permitted OS-provided client libraries and protocol bindings under Rule 0. No Rust binding crates should be introduced.

---

### Phase 16 — Web support, text, media and developer tools

**Goal:** extend the desktop engine to the browser and improve text shaping, media support and debugging across platforms.

The [portable hosts](PORTABLE.md) implement browser, UIKit and Android presentation and input. See the [runtime contract](PORTABLE-RUNTIME.md) for cooperative task scheduling and [website guide](SITES.md) for HTML and CSS.

Other areas covered by this phase include:
- General image decoding and encoding.
- SVG parsing and rendering.
- Markdown parsing and layout.
- QR encoding.
- Advanced international text shaping.
- Custom GPU programs.
- Accessibility bridges.
- Developer inspection, event replay and time-travel debugging.

A WebAssembly target requires a separately defined browser-host boundary. Rust documents that ordinary standard-library threading and filesystem behavior are unavailable on `wasm32-unknown-unknown`. See [Rust platform support](https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-unknown.html).

Browser imports live in the platform module and are documented in the [portable ABI](../mobile/ABI.md).

---

## 18. Subsystem dependencies

### Dependency graph

```text
                  Phase 1
                     │
      ┌──────────────┼───────────────┐
      ▼              ▼               ▼
  Scene + CPU    Element + Tree    Runtime
      │              │               │
      │              ▼               │
      │            Layout            │
      │              │               │
      │        ┌─────┴──────┐        │
      │        ▼            ▼        │
      │      Input        Probes     │
      │        │                     │
      │    ┌───┴────────┐            │
      │    ▼            ▼            │
      │ Overlay      Scroll          │
      │    │            │            │
      ▼    ▼            ▼            ▼
      Canvas      Text + Editor   Native host
      │                  │           │
      └──────────────────┴─────┬─────┘
                                ▼
                           Metal renderer
                                │
                         Widget completion
                                │
                       Additional platforms
                                │
                        Capability closure
```

Text foundations, the software renderer, and runtime internals can progress independently at the beginning. Avoid simultaneous development of dozens of widgets before these contracts stabilize.

---

## 19. Mandatory verification strategy

### 19.1 Preserve the existing workflow

The project explicitly requires TDD, clean linting, geometry probes and visual inspection in `AGENTS.md:62–70` and `docs/UI-CHECKLIST.md:5–34`.

All future build work uses:

```bash
./scripts/dev.sh check

./scripts/dev.sh test --test widget_tree
./scripts/dev.sh test --test runtime
./scripts/dev.sh test --test scene

./scripts/dev.sh check-all
```

The wrapper runs formatting, Clippy with warnings denied, a build with Rust 1.85 and the tests side by side, and names every fault in one run. See `scripts/check-all.sh`. Test programs run several at a time (`scripts/test-programs.sh`). One that fails runs again alone, and the summary names it if it then passes.

Every visual demo supports headless rendering and native interactive preview.

```bash
./scripts/dev.sh snapshot hello -- \
  --snapshot .private/evidence/hello-dark.png

./scripts/dev.sh snapshot hello -- \
  --snapshot .private/evidence/hello-light.png --light

./scripts/dev.sh preview hello
```

The snapshot and preview implementations are in `scripts/dev.sh:148–185`.

### 19.2 Required visual matrix

| Dimension | Values |
|---|---|
| Theme | Dark, Light |
| Interaction mode | Desktop, Compact |
| Scale | 1×, 2× |
| Width | Narrow, standard, wide |
| Interaction | Idle, hovered, focused, pressed, disabled, invalid |
| Motion | Normal, reduced |
| Content | Empty, standard, long, multilingual |

Every widget must pass the existing four mandatory theme/compact combinations. The remaining dimensions should be exercised according to widget behavior and risk.

### 19.3 Canonical integration demos

| Example | Proves |
|---|---|
| `preview` | Theme, tokens, typography |
| `textbox` | Backward compatibility |
| `counter` | Application and messages |
| `tasks` | Async workers, timers and cancellation |
| `keyed_fields` | Persistent identity |
| `layout` | Constraint composition |
| `interaction` | Focus, actions and capture |
| `workspace` | Virtual scrolling and split panes |
| `overlays` | Layering and dismissal |
| `editor` | Text selection and editing |
| `drawing` | Canvas and path geometry |
| `multi_window` | Independent native windows |
| `metal_gallery` | CPU/GPU visual parity |
| `render_stress` | Frame performance and memory |

### 19.4 Deterministic testing

Introduce a headless application harness sharing the same runtime and dispatch implementation as native windows.

```rust
pub struct TestApp<A: Application> {
    runtime: Runtime<A>,
    clock: ManualClock,
    clipboard: MemoryClipboard,
}
```

```rust
impl<A: Application> TestApp<A> {
    pub fn dispatch(
        &mut self,
        window: WindowId,
        event: Event,
    ) -> Result<(), Error>;

    pub fn advance(&mut self, duration: Duration);

    pub fn audit(
        &mut self,
        window: WindowId,
    ) -> Result<Vec<ProbeFinding>, Error>;

    pub fn snapshot(
        &mut self,
        window: WindowId,
    ) -> Result<Pixmap, Error>;
}
```

Use logical time for animation, timers and caret tests. Avoid wall-clock sleeps and timing-sensitive assertions.

### 19.5 Strengthening Rule 0

Keep all three dependency sections present and empty.

Add verification for:

- Root dependency entries.
- Target-specific dependency entries.
- Dependency subtables.
- Renamed dependencies.
- Build dependencies.
- Dev dependencies.
- Unexpected resolved packages in `Cargo.lock`.
- Workspace dependency inheritance if the project ever adopts workspaces.
- Native bindings introduced outside `src/platform/`.

The current guard already covers the ordinary dependency section forms. See `tests/zero_deps.rs:13–37`.

A future wrapper-level Cargo metadata check can confirm that the resolved graph contains only permitted project packages, without adding a manifest-parsing crate.

---

## 20. Major engineering pitfalls and trade-offs

| Risk | Recommended mitigation |
|---|---|
| Borrowed view becomes self-referential runtime state | Build views in scoped passes and retain owned results |
| Rebuilding views destroys focus or selection | Persistent keyed state tree |
| Unkeyed list reorder changes state ownership | Keyed collection builders and duplicate-key diagnostics |
| Dynamic state downcast failure | State tags, checked downcasts and explicit reconciliation errors |
| Event recursion causes conflicting mutable borrows | Queue UI requests and messages after dispatch |
| Async executor loses a wakeup | Explicit scheduling state machine and concurrency stress tests |
| Blocking work starves futures | Separate bounded blocking pool |
| Stale workers publish obsolete results | Cancellation tokens and subscription generations |
| Transparent rendering changes during batching | Preserve painter order unless independence is proven |
| Dirty rendering leaves visual residue | Include old and new inflated paint bounds |
| Glyph cache grows indefinitely | Memory budgets, eviction and generation validation |
| Font metrics differ between machines | Deterministic fixture fonts where permitted, plus native font tests |
| Complex scripts produce broken editing | Grapheme, bidi and shaping conformance suites |
| IME duplicates committed characters | Route native text through one authoritative path |
| Objective-C signature mismatch | Architecture-specific wrappers and native ABI tests |
| CPU updates in-flight GPU resources | Bounded completed-frame resource reuse |
| Large lists create quadratic probe work | Virtualization and spatial overlap checks |
| Unnecessary idle CPU usage | Demand-driven frames, parked workers and scheduled deadlines |
| GPU backend leaks into widget APIs | Renderer-neutral scene and resource handles |
| Visual consistency drifts across widgets | Semantic styles, shared primitives, automatic probes and gallery inspection |

### Principal cost of zero dependencies

The largest commitments will be:

1. International text shaping and font fallback.
2. Native platform integration and IME.
3. Graphics drivers, resource lifetime and backend parity.
4. Accessibility adapters.
5. Image formats and SVG.
6. Web support.
7. Correct asynchronous scheduling.

These are long-term infrastructure projects. They should have independent correctness suites, maintainers and explicit capability milestones.

---

## 21. Definition of done

Rusty GUI reaches the proposed **desktop application infrastructure milestone** when:

- Applications are expressed through `Application`, messages and declarative views.
- Widget state survives compatible declarative rebuilds.
- Focus, pointer capture, cursor handling and actions are centralized.
- Layout containers compose without manual coordinate bookkeeping.
- Scrollables and virtual lists handle large content.
- Overlays share one positioning and interaction system.
- TextInput and TextEditor share one editing and text-layout implementation.
- Clipboard and IME work in live native applications.
- Multiple independently configured windows are supported.
- CPU and Metal render the same ordered scene.
- Idle applications stop requesting frames.
- Every composed screen can be audited automatically.
- Existing theme, accessibility, motion and geometry requirements remain enforced.
- The dependency sections remain strictly empty.

Phase 16 covers the remaining work on Web support, advanced text, media and developer tools.

### Recommended first integration milestone

Rebuild the existing TextBox showcase declaratively:

```rust
fn view(&self, _: WindowId) -> Element<'_, Message> {
    container(
        column![
            text("TextBox").heading(),

            text("Name").label(),
            text_input("Your name", &self.name)
                .on_input(Message::NameChanged),

            text("Email").label(),
            text_input("Email address", &self.email)
                .on_input(Message::EmailChanged)
                .invalid(self.email_invalid),

            text("Disabled").label(),
            text_input("Unavailable", "")
                .disabled(true),

            button("Save")
                .primary()
                .on_press(|| Message::Save),
        ]
        .spacing(Space::S3),
    )
    .padding(Space::S5)
    .surface()
    .into()
}
```

The current showcase requires 376 lines, including manual focus, geometry, painting and event routing in `examples/textbox.rs:44–337`.

The replacement should require application-specific state, messages and declarative composition only. It should produce equivalent visual quality while passing automatic probes and supporting keyboard navigation through the shared runtime.

This milestone exercises the architectural boundaries with an existing widget before extending the framework.

---

## 22. Verification limits

The API sketches illustrate design goals. Performance budgets require measurements on representative hardware. Native builds and runtime tests on each supported macOS version and architecture are needed to verify deployment compatibility.
