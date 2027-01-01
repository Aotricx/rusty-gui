# One Rust application on desktop, the web, iOS and Android

Use the existing desktop window host for macOS, Linux and Windows. Use the
[portable entry point](../examples/portable.rs) for the browser, UIKit or
Android. They mount the same GalleryApp widget and share input handling,
state, focus, layouts, animations and theme selection. For public pages,
[the HTML renderer](SITES.md) writes semantic content and CSS directly.
It also renders read-only content from selected widget semantics.

## Build a site

Install a stable Rust toolchain with the wasm32-unknown-unknown standard
library and Node.js 22 or later for verification. Run these commands from a
checkout. No JavaScript packages, bundler or external Rust crates are needed.

```sh
rustup target add wasm32-unknown-unknown
./scripts/web.sh .private/www
```

Serve the output directory over HTTP or HTTPS. Open site.html for the responsive
HTML pages and index.html for the interactive gallery. Query parameters include
`?section=calendar&dark`, `?section=controls&light` and `?section=email`.
The gallery's standard theme follows the browser preference at mount. A
screen reader can inspect the accompanying DOM. When a list opens again, check
that the reader and the canvas show the same rows. Set scroll offsets only after
the browser has attached the list and all its parents.

When a widget cycles keyboard
focus internally, dismiss popovers and use Escape then Tab to leave the surface.
A widget that takes Escape itself, such as a terminal, cannot hold the keyboard:
press Escape twice, then Tab or Shift+Tab.

### Shared components

The interactive gallery accepts `?section=browser`, `?section=desktop` and
`?section=code`. Use the same route names with the native `--section` option.
The compact tab labels are Tree, Desk and Code.

* **Files.** Supply named `BrowserEntry` siblings with unique names and no
  slashes. Use `FileBrowser::lazy` for a remote root. On each event drain
  `take_request()`, fetch the requested resource through the host and call
  `supply_folder`, `fail_folder` or `supply_preview` on the UI thread. Schedule
  a redraw when the data arrives. A path is a display identifier. Resolve
  requests within the files the user has chosen to share. Mobile and web
  apps can supply entries from a document picker, cloud service or memory.
* **Computer use.** Supply shared RGBA frames with `DesktopView::set_frame`.
  Positions use fractions of the contained image. Merge the response from
  `pointer_mut().move_to` or `click` and forward ticks until completion.
  Use `paint_annotated` for native text labels above the frame. The local
  demo emits targeting events inside the view. The host controls session
  permissions and decides how to handle `ControlBar` requests.
* **Code.** Feed conversation IDs and per-file edits to `ThreadSidebar` and
  `ChangeReview`. Save review state in the application if it should persist
  beyond the current session. Each file accepts one contiguous excerpt.

When adding a widget, include it in the [portable catalog](../tests/portable_widgets.rs).
CI compiles the catalog on the browser and native mobile targets. Desktop
tests also drive the portable host through input, focus and IME changes.
The web checks exercise every gallery route with both themes and both
input layouts. Native system services such as a shell process or file
picker still require host integration.

### Respect display preferences

The supplied [browser host](../web/host.mjs) listens for system motion changes
and forced colors. It stops inertial scrolling when motion reduction takes
effect. Keep the application preference separate so a system change is
reversible. Use the [design system](UI-DESIGN.md) for the effective motion,
spacing and contrast rules.

The host measures a root font unit and scales the logical viewport while
preserving room for a compact layout. The canvas, semantic tree, native
editor and pointer coordinates must follow that same transform. Preserve
browser page zoom and pinch gestures when embedding the surface. A drawing that
zooms itself, such as `Scene3d`, is the exception: on it a pinch is for the
drawing, with fingers and on a touchpad, and beside it for the page. A widget
of your own asks for this with `LayoutNode::with_view_gestures`. Test text
spacing on the [semantic page](SITES.md#check-reading-and-reflow) separately.
CSS text overrides do not reflow glyphs drawn into canvas.

### Mount an application

An application of your own needs two small pieces and Cargo. The folder
[`template`](../template/README.md) is a project that has both.

The library of the package (`src/lib.rs`) exports the root widget. The factory
gets whether the page is dark, whether motion is reduced and the route:

```rust,ignore
#[cfg(target_arch = "wasm32")]
mod page {
    use super::{App, open};
    use rusty_gui::{Theme, platform::portable::PortableHost};

    rusty_gui::export_portable!(App, create);

    fn create(dark: bool, _still: bool, _route: &str) -> PortableHost<App> {
        PortableHost::new(open(dark), Theme::default_dark())
    }
}
```

And a second program, `src/bin/web.rs`, builds the page:

```rust,ignore
fn main() -> Result<(), String> {
    rusty_gui::platform::web::main(env!("CARGO_MANIFEST_DIR"), "My app")
}
```

```sh
rustup target add wasm32-unknown-unknown
cargo run --bin web -- --serve
```

It writes a complete folder to `target/web` and shows it on
`http://127.0.0.1:8080`. Any web server can deliver that folder. `--debug` builds
faster and larger, `--out <folder>` writes elsewhere. Files in a folder `web` of
the package are added and replace those of the same name, such as an
`index.html` of your own. Give the package `default-run` so that `cargo run`
still opens the window.

Do not write `crate-type = ["cdylib"]` into Cargo.toml, as other guides to
WebAssembly say. The program above asks for it when it needs it. In Cargo.toml it
also applies to Windows, where GNU tools cannot link a library with this many
names. For the native mobile targets build the library as a staticlib, see
[iOS](../mobile/ios/README.md) and [Android](../mobile/android/README.md).

The root can also wrap a reactive application with ApplicationHost, and
[examples/portable.rs](../examples/portable.rs) shows a factory that follows the
settings of the system. Each browser mount has an independent module instance.
In a custom HTML page, import host.mjs, include the host styles from
gallery.css, and give the containing element a definite size. The host styles
start at the comment that names them. Keep the gallery's global page styles
above that comment separate from embedded sites.

```js
import { mount } from './host.mjs';
const surface = await mount(document.querySelector('main'),
    new URL('./portable.wasm', import.meta.url), {route:'controls',dark:false});
// Release listeners, timers, observer, frame callbacks and Rust state at unmount.
surface.destroy();
```

The host paints only the areas of its canvas that are new. A host of your own can do the same with
`rg_patches`, see the [ABI](../mobile/ABI.md#lifecycle-and-ownership). A hidden page draws nothing
and wakes the application only for its own timers.

A page with several applications compiles the module once and passes it in
place of the address. Each mount still gets its own instance and memory.

```js
const module = await WebAssembly.compileStreaming(fetch('./portable.wasm'));
const first = await mount(document.querySelector('#first'), module, {route:'controls'});
const second = await mount(document.querySelector('#second'), module, {route:'data@ember'});
```

The route is passed to the application's factory. The gallery reads a section
and an optional theme preset from it, such as `data@ember`, so a host page can
open the gallery in its own colors. The [documentation site](SITES.md#build-the-documentation-site)
embeds the gallery this way.

Inside an article an application that scrolls by itself traps the finger of the reader. With
`fit: true` it is as high as its root measures without a limit, and grows and shrinks with it. The
page scrolls under a finger and the wheel, while taps and sideways drags reach the application.
Give the containing element a width and no height. The live examples of the documentation site do
this on phones.

The optional `compact(width, height, coarse)` callback
selects touch layout in logical pixels. Set `trustedInput` to ignore synthetic
surface input, including synthetic events on the accessibility mirror. A paste
over 16 MiB is refused and reported to `onInputRejected(kind, bytes)`. Copy buttons
write the system clipboard during the press, which browsers allow only in a
secure context (HTTPS or localhost). On a Mac, Control+C, V and X reach the
application as keys and Command keeps its clipboard meaning. Elsewhere Ctrl+C
and Ctrl+X reach a focused terminal as control bytes and Ctrl+V pastes. Use `onActivity(exports, send)` to drain work after input and frames.
Call `send(28)` later when a reply arrives. Never reenter the event loop from
the callback. Runtime failures release the mount and call `onError(error)`.
Initialization failures reject the mount promise. Run `node --test tests/browser_mount.mjs`
for the isolated host checks.

A widget that handles its own long presses, swipes and vertical dragging can opt
into `touchDrag: true`. The page then handles fingers as it did before, and not as
[described below](#fingers-in-a-browser). The widget gets a primary pointer down immediately and axis-locked
moves beyond seven logical pixels. Treat a release at `(-1, -1)` as cancellation.
Vertical momentum arrives as scroll events after release unless motion is reduced.
Text inputs retain deferred taps and scrolling. Sliders keep their direct dragging.
Test actual touch contacts in the browser as well as widget-level pointer events.

#### Fingers in a browser

A finger goes to Rust as it is, as on iOS and Android. It scrolls with the momentum of the system,
and one that rests selects text. The host shows a menu to cut, copy and paste and a magnifier,
because a browser has none for a canvas. Pass `labels: {cut, copy, paste, selectAll, menu}` for
words in another language. While the keyboard is open the application ends above it. A pen does the
same as a finger on a phone or tablet, and draws and selects like a mouse on a computer.

A browser may refuse the clipboard, for example in a frame of another site. Pass
`writeClipboard(text)` to copy in your own way then, and `readClipboard()` to ask for the words, such
as with a field to paste into. It gives a promise of the text, or of nothing when the person changes
their mind.

Cut in the menu removes the words only after the browser accepted them, so `writeClipboard` should
reject its promise when the copy did not happen.

With `back: true` the back button or gesture of the phone closes a dialog or a page before it leaves
the site. The host adds an entry to the history of the page for that, so leave it out when a router
of your own does the same.

The host focuses a hidden text field inside the tap, so a phone keyboard opens on the
first one. iOS sends the tap's mouse events after that, possibly to a page element that
the keyboard moved under the finger. The host cancels their default action, which would
take the focus back and close the keyboard. A `mousedown` listener on the page still runs.
Check the first tap in iOS Safari itself, because desktop WebKit does not do this.

### Build for a phone

On an edge-to-edge screen, Tab in a scrollable page and keyboard selection in a virtual list bring the focused control or row above the home indicator. Pass the system insets to the host whenever they change.

`PortableHost` takes a few callbacks that only a phone needs. Each is optional.

| Call | For |
| --- | --- |
| `on_appearance` | Light, dark, more contrast and the text size of the system. Answer with the theme, for example `theme.with_text_scale(look.text_scale)` |
| `on_save` | Words that bring a person back to the same page with the same draft after the system ended the app. Leave out secrets, they are kept unencrypted. Settings that hold for every start belong into `platform::saved` |
| `on_route` | A link or a notification while the app is open. Anybody can make a link, so show a place and never do what it says |
| `edge_to_edge` | Draw under the status bar and to the lower edge. Keep text and controls inside `overlay::safe_area()`. Scroll areas, sheets, menus and the widgets for phones do it by themselves |

Say what a field is for with `TextBox::with_kind(TextKind::Email)`, so the keyboard shows the right
keys and offers what the phone knows. `platform::haptic::haptic` gives a tap for what a finger
caused. `Grid::fitting(160.)` has as many columns as there is room for, so the same page works
upright, on its side and on a tablet. A layout for two panes asks for the width and not for the
device, since a phone app on a tablet may share the screen.

Text that you draw yourself, such as a page of a document, can be selected with a finger like every
other text. Select as for a mouse, with `CursorIcon::Text` over the text, a word for a double click
and the shortcut to copy. Then say in `paint` where the selection stands, with `TextLayout::mark` or
`text::mark_selection`. The phone adds the handles, the magnifier and the menu. An application that
paints with another theme than its host gives the handles their color with `text::mark_color`.

For mobile packaging follow the [UIKit guide](../mobile/ios/README.md) and
[Android guide](../mobile/android/README.md). Both use native views, local
Rust static libraries and the [same scene format](../mobile/ABI.md). The
example supports one live application per native UI thread. Each application
owns its own bundle identity, launcher assets and release credentials.

## Why this boundary

- One retained Rust tree records a painter-ordered Scene. A compact command
  buffer conveys resolved coordinates, clips, colors, glyph runs and image
  IDs. Native hosts cache images with bounded memory. On a cache miss they
  borrow immutable RGBA for the current frame. This avoids repeated software
  rasterization and copying full-screen pixel buffers. It also follows the
  Android team's [JNI guidance](https://developer.android.com/ndk/guides/jni-tips)
  to minimize marshaling.
- Canvas 2D handles browser rasterization, including the system font and
  complex text rendering. The browser chooses hardware acceleration. Rust
  caches text widths, bounds pixel scale, and reuses immutable textures.
  [Canvas performance guidance](https://developer.mozilla.org/en-US/docs/Web/API/Canvas_API/Tutorial/Optimizing_canvas)
  informed the opaque canvas and image caching. A second GPU shader renderer
  is unnecessary for the v1 command set.
- Only the host has a font. Words in a layer that moves, scales or fades reach it
  as text. A rotated layer with words and `render_to_pixmap` are painted in Rust,
  where every letter would be an empty box. Ship such a picture as a file.
- Frame invalidation is distinct from a request for a later animation tick.
  Use [requestAnimationFrame](https://developer.mozilla.org/en-US/docs/Web/API/Window/requestAnimationFrame),
  [CADisplayLink](https://developer.apple.com/documentation/quartzcore/cadisplaylink)
  or the Android display scheduler. Idle surfaces skip painting. Layout or
  focus changes invalidate semantics. A revision number skips duplicate
  platform updates while the caret blinks.
- The [browser runtime](PORTABLE-RUNTIME.md) schedules timeouts separately.
  A browser cannot run arbitrary synchronous filesystem, process or socket
  code from the desktop. Supply asynchronous app services for HTTP, storage,
  uploads, authentication and live data. Use Workers for CPU-heavy work.
- The host forwards pointer and wheel events, keyboard shortcuts, composition,
  clipboard input and OS accessibility actions. A real editor carries mobile
  keyboard events in the browser. It handles both
  [beforeinput and input](https://developer.mozilla.org/en-US/docs/Web/API/Element/beforeinput_event)
  because some composition events cannot be canceled. The DOM mirror exposes
  widget semantics. It is separate from static pages, where links and forms
  have built-in browser behavior.
- Words from dictation stay in the editor until a key, a finger or the focus ends
  them, and only what the phone changed about them reaches the widget. Clearing
  the editor after each event would write every word again when the phone
  corrects itself.

## Serve it with a policy

A page that shows account terminals and chats needs these response headers. The
same values ship in [web/_headers](../web/_headers), which the build copies next
to the gallery.

```
Content-Security-Policy: default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self'; media-src 'self' blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'
X-Content-Type-Options: nosniff
Referrer-Policy: no-referrer
Cross-Origin-Opener-Policy: same-origin
```

`frame-ancestors` is what stops another site framing the page to steal clicks,
and browsers ignore it in a `<meta>` element, so it must be a header.
`wasm-unsafe-eval` allows WebAssembly compilation only. Add your API origin to
`connect-src` (for example `connect-src 'self' wss://api.example.com`) and keep
everything else closed. The host writes text with `textContent` and never needs
`unsafe-inline` or `unsafe-eval`.

## Site delivery and validation

Deploy only the generated directory. Serve .wasm as `application/wasm`
for [streaming compilation](https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/instantiateStreaming_static)
and .mjs as JavaScript. Keep assets at relative URLs. Enable Brotli or gzip.
Deploy matching module and host files atomically. Version the enclosing
directory or require revalidation for stable names. Exclude assets from any
single-page HTML rewrite. A restrictive script policy must permit same-origin
modules and WebAssembly compilation. Keep server-only data out of static files.
The demo has no backend, user accounts or production configuration.

The CI matrix builds desktop, browser, iOS and Android artifacts. Node
checks exercise the gallery. The browser fixture embeds the built assets
and runs in an isolated headless Chrome profile. After generating the output
directory, run both modes from the repository root.

```sh
CHROME=/path/to/chrome node tests/browser-ci.mjs .private/www
CHROME=/path/to/chrome node tests/browser-ci.mjs .private/www --adaptive
```

CI also tests the shipped HTML and module entry points in Chrome, Firefox and
WebKit. The test driver is installed outside the project. It is absent from
the runtime and the downloadable `web-gallery` artifact. To run locally with
Node.js 22 or later, use an isolated directory and the corresponding browsers.

```sh
driver=$(mktemp -d)
npm install --prefix "$driver" --no-save --ignore-scripts --no-package-lock playwright-core@1.63.0
"$driver/node_modules/.bin/playwright-core" install chromium firefox webkit
PLAYWRIGHT_CORE="$driver/node_modules/playwright-core" node tests/browser-engines.mjs .private/www chromium firefox webkit
```

The driver serves the generated files from memory in isolated contexts,
checks the section menu and each deep link, and tests fallback behavior.
A WebKit engine run does not cover the Safari application or its device UI.

`PLAYWRIGHT_CORE=… ./scripts/speed.sh` measures each widget at phone width. It reports the cost
of the first picture, pictures drawn at rest and the average cost of a picture during interaction.
Chromium slows the processor four times. WebKit times are multiplied by four after the run, so the
widget can choose a different level of detail. Use `--json file` to keep both the widget time and the
canvas time. Add them for the frame time. With `--same` the script compares painting in parts with
painting whole in Chromium.

Run `PLAYWRIGHT_CORE=… ./scripts/speed.sh .private/speed --counts` to check the drawing budgets.
It drives the same interactions at full detail with a fixed clock. It checks average commands and bytes
per moving picture, counting each new texture once, including its pixels. A texture uploaded before
the gesture costs no more bytes during the gesture. Timing alone never fails this check.

The browser host calls the optional Wasm export `rg_canvas_drawings` before `rg_init` to accept
curves, turned textures, dots and shaded charts ([commands 9–12](../mobile/ABI.md#browser-canvas-drawings)). Keep `host.mjs`,
`scene.mjs` and `scene3d.mjs` together when updating. Earlier hosts and the native mobile platforms continue to get
the original stream without opting in.

A module using [Scene3d](site/scene3d.md) imports `env.rg_scene3d`. The host uses an
alpha-enabled UI canvas for these modules and composites the WebGL 2 canvas through a
clipped opening. The graphics canvas ignores pointer events. Custom hosts without WebGL
can supply a function returning zero for all calls. Delivery of the geometry, picking
and recovery after a device loss require no readback of the graphics canvas.

The ordinary run checks the static page at multiple widths and font sizes,
plus canvas input, composition, keyboard navigation, scrolling and unmount.
The adaptive run requests forced colors and reduced motion. For an inspectable
fixture, add `--prepare` to produce a standalone HTML file beside the build
directory. Keep test fixtures out of deployment. Check actual browser zoom,
screen-reader output and text entry on each target platform separately.

Use the native device checks in the mobile guides alongside CI. Distinguish CPU recording,
offscreen drawing, frame intervals and [missed frame deadlines](https://developer.android.com/topic/performance/issues/render)
when comparing measurements. Check target devices, high refresh rates,
keyboard languages, accessibility tools, suspend/resume and low memory
with the real application before shipping.
