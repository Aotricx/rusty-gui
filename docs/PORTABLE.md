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
screen reader can inspect the accompanying DOM. When a widget cycles keyboard
focus internally, dismiss popovers and use Escape then Tab to leave the surface.

### Mount an application

The root can implement Widget directly or wrap a reactive application with
ApplicationHost. Start with examples/portable.rs and substitute the factory.
Use the same crate type declaration as the portable example in Cargo.toml.
The build driver selects cdylib for WebAssembly and staticlib for the native
mobile targets. Each browser mount has an independent module instance.
In a custom HTML page, import host.mjs, include the surface styles from
gallery.css, and give the containing element a definite size. Keep the
gallery's global page styles separate from embedded sites.

```js
import { mount } from './host.mjs';
const surface = await mount(document.querySelector('main'),
    new URL('./portable.wasm', import.meta.url), {route:'controls',dark:false});
// Release listeners, timers, observer, frame callbacks and Rust state at unmount.
surface.destroy();
```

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

## Site delivery and validation

Deploy only the generated directory. Serve .wasm as `application/wasm`
for [streaming compilation](https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/instantiateStreaming_static)
and .mjs as JavaScript. Keep assets at relative URLs. Enable Brotli or gzip.
Deploy matching module and host files atomically. Version the enclosing
directory or require revalidation for stable names. Exclude assets from any
single-page HTML rewrite. A restrictive script policy must permit same-origin
modules and WebAssembly compilation. Keep server-only data out of static files.
The demo has no backend, user accounts or production configuration.

The CI matrix builds desktop, browser, iOS and Android artifacts. Browser
checks exercise all nine sections across two sizes and themes in Node and
run real Canvas, keyboard, search, composition, scrolling, navigation and
unmount checks in headless Chrome. Run the latter locally with
`CHROME=/path/to/chrome node tests/browser-ci.mjs .private/www`.
For live HTTP testing copy tests/browser.html into an isolated test build
and open browser.html. Exclude it from deployment. In addition to CI use
the native device checks in the mobile guides. Distinguish CPU recording,
offscreen drawing, frame intervals and [missed frame deadlines](https://developer.android.com/topic/performance/issues/render)
when comparing measurements. Check target devices, high refresh rates,
keyboard languages, accessibility tools, suspend/resume and low memory
with the real application before shipping.
