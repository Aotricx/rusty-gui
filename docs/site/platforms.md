# Platform support

One codebase runs on three desktop systems, in browsers, on iOS and Android, and with no display at all. Operating-system calls are written by hand as foreign-function declarations in `src/platform/`. No binding crates are involved.

| Target | Windowing and graphics | Verified by |
| --- | --- | --- |
| **macOS** | AppKit windows, Metal with a CPU fallback, CoreText emoji and CJK fallback, IME through `NSTextInputClient`, native menus, open and save panels, drag and drop, an accessibility bridge | Native CI and off-screen Metal rendering |
| **Linux** | X11, loaded with `dlopen("libX11.so.6")` when a window opens, input methods through IBus and Fcitx, dead keys and Compose, plus a POSIX pseudo-terminal | Headless CI. Reports from live X11 sessions are welcome |
| **Windows** | Win32 windows drawn through GDI, with file drops from the shell | Native Windows CI. Reports from live windows are welcome |
| **Web** | WebAssembly drawing to a canvas, with an accessibility tree mirrored into the page | Node and Chrome checks in CI |
| **iOS** | UIKit, Core Graphics and Core Text, films through AVFoundation | A simulator smoke test and an unsigned arm64 device build |
| **Android** | Android Canvas through JNI, films through MediaPlayer | ARM64 and x86-64 packages, and a device test script |
| **Headless** | `HeadlessHost` on the tiled CPU renderer, writing PNG files | Linux, macOS and Windows CI |

## Desktop

`run_window` opens a window and runs your root widget until it closes. A `WindowConfig` sets the title, size and theme. File dialogs, the menu bar, context menus and the system tray are in `rusty_gui::platform::dialogs`.

```sh
cargo run --release --example gallery
```

On Windows, leaving fullscreen restores the saved window position. If the display was unplugged and the window would be completely off screen, it opens in the work area of the current display.

On a Wayland desktop a program runs through XWayland. With monitors of different scale, Plasma has such programs draw for the largest one and shrinks their windows on the others. Rusty GUI asks KWin for the real pixels of each monitor and draws a window for the one it lies on, so text stays sharp there too. GNOME is not covered by this.

On X11, changing the desktop scale while the app runs keeps a normal window inside the desktop work area. The window moves just enough to fit beside the panels. The window manager still sizes maximized windows, and an app places its own floating panels.

Because Linux loads X11 at run time, the crate compiles on machines with no X11 development packages installed, which is why continuous integration can build and test it on a plain container.

On Linux, `platform::more_contrast()` also recognizes a desktop portal that reports the GNOME high-contrast switch as a boolean.

On X11, hiding a background window leaves a pending accent or composition in the active window. Clicking or tapping another window commits a pending syllable in the field where you typed it.

### Clipboard

Windows ends clipboard text at the first null character. Copying text that contains one returns an error and leaves the clipboard alone. Cut keeps the selection in the document.

On X11 and XWayland, Paste and middle-click accept Unicode text, plain text from a desktop bridge and Latin-1 text from older X11 applications. Both `charset=utf-8` and `charset=UTF-8` work. A clipboard manager must keep a copy if you want to paste after the source program exits.

On X11, copying a relative file path uses the application’s working directory so the file manager receives its full path.

On Linux, a dropped or pasted file link can name a local path, localhost or the computer’s own hostname. A link naming another computer never selects the same path on this one.

### Links to your app

A web page or a message can hold a link such as `acme://note/7` that opens your application. On macOS name the scheme under `CFBundleURLTypes` in the `Info.plist` of the app bundle, and listen before the window opens:

```rust,no_run
use rusty_gui::platform::{WindowHandle, opened::on_open_address};
use rusty_gui::prelude::*;
use std::sync::Arc;

const LINK: u64 = 1; // your own number for this news

fn main() -> Result<(), String> {
    let handle = WindowHandle::new();
    let window = handle.clone();
    on_open_address(Arc::new(move |address| {
        window.post_user_event(LINK, address);
    }));
    let place = shared(Text::new("No note is open"));
    let words = place.clone();
    let screen = WindowRoot::new(place).on_event(move |_, event| {
        if let Event::User(news) = event {
            // Anybody can write such a link. Take only what you know.
            let note = news.data.strip_prefix("acme://note/").and_then(|n| n.parse::<u32>().ok());
            if let (LINK, Some(note)) = (news.tag, note) {
                words.borrow_mut().set_text(format!("Note {note}"));
            }
        }
    });
    let config = WindowConfig::desktop("Notes", 600, 320, Theme::default_dark());
    run_window(config.with_handle(handle), screen)
}
```

The link that started the program comes too. On Windows and Linux the system starts the program with the link as an argument. `platform::single_instance` hands it to the one that already runs. A link should only show something. Ask before it changes, sends or deletes.

### Read aloud

`platform::speech` reads text with the voices of macOS, Windows and Linux and says which word it is at. [Read aloud](read-aloud.md) shows a button for it.

### Touch screens

On a Windows or Linux laptop with a touch screen, a finger scrolls and throws lists, holds for the menu, selects a word with handles, pinches, and moves what follows a pointer, such as sliders and dividers. Widgets need nothing for it. A window that Linux runs through XWayland gets fingers too. A pen works as a mouse. The on-screen keyboard is the one of the system, and the app is not told what it covers.

### Typing on Linux

Chinese, Japanese and Korean input works in every text widget with IBus or Fcitx, versions 4 and 5. The text being composed stands in the line, and the candidate window opens at the caret. Nothing has to be set up in the app: it takes the framework that `XMODIFIERS`, `GTK_IM_MODULE` or `QT_IM_MODULE` names, or else the one that is running. When neither runs, dead keys and Compose sequences follow the table of the current language, and the person's own `~/.XCompose`. Older programs that speak only XIM, such as `uim` or `scim`, are not supported.

A field for secrets should call `rusty_gui::input::set_ime_secret()` from `ime_cursor_rect`, as `SecureInput` does. Its keys then never leave the app.

```sh
cargo run --release --example typing
```

## Browsers

The same application compiles to WebAssembly and draws to a canvas. A small host module forwards pointer, keyboard, IME and clipboard events, and mirrors the accessibility tree into the page so assistive technology can reach every control. The [live gallery](/gallery/) and the demos on this site are built this way.

For an application of your own, a program of three lines writes the finished page, with nothing to install besides the Rust target:

```sh
cargo run --bin web -- --serve
```

[Mount an application](../PORTABLE.md#mount-an-application) shows it, and [`template`](../../template/README.md) is a project that has it. [One application on every platform](../PORTABLE.md) covers the build, embedding and delivery. [Browser scheduling](../PORTABLE-RUNTIME.md) explains how timers and frames are driven. For pages that should be ordinary HTML, [HTML sites](../SITES.md) describes the semantic page writer.

## Phones

iOS and Android run the same Rust application behind native views. The [iOS host](../../mobile/ios/README.md) and the [Android host](../../mobile/android/README.md) explain packaging, and the [host interface](../../mobile/ABI.md) documents the functions they call.

An app feels like one of the phone's own. Scrolling, the end of a list, handles, the menu for selected text, the magnifier, the back gesture and the taps a finger feels follow the system it runs on. The keyboard never covers the field, and shows the keys the field needs. Light, dark and the text size come from the settings of the phone. Films play on with the screen off and stop for a call. A phone sleeps while nothing moves.

`examples/phone` is an app to start from, with chats, a terminal, a film, pictures and settings. Try it in a window with `cargo run --release --example phone`, or build it for both systems.

```sh
RUSTY_GUI_APP=phone mobile/ios/build.sh simulator
RUSTY_GUI_APP=phone mobile/android/build.sh
```

[Build for a phone](../PORTABLE.md#build-for-a-phone) says what an app does itself. In the browser of a phone the same app scrolls, selects and types in the same way.

## No display

`HeadlessHost` needs nothing from the operating system. It lays out a widget, dispatches events, audits the result and renders it with the CPU renderer. Use it in tests and to write snapshots on a build server.

```sh
cargo run --example gallery -- --section data --snapshot .private/evidence/data.png
```
