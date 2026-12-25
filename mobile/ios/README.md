# UIKit host

The iPhone and iPad sample links the Rust gallery into a native Swift executable. It has no JavaScript runtime, web view, package dependencies, or network requirement. The deployment target is iOS 16.

## Build and exercise

Use a Mac with the full Xcode toolchain selected and a compatible simulator runtime installed. From the repository root on Apple silicon, run

```sh
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
mobile/ios/build.sh simulator
mobile/ios/build.sh device
mobile/ios/test.sh
```

For an Intel simulator, replace `aarch64-apple-ios-sim` with `x86_64-apple-ios`. Set `IOS_DEVICE_TYPE` to an installed CoreSimulator device type identifier if the default iPhone 16 Pro is unavailable.

The simulator app is `target/ios/simulator/Gallery.app`. To run it on a particular booted simulator, use its UDID from `xcrun simctl list devices`.

```sh
xcrun simctl install "$UDID" target/ios/simulator/Gallery.app
xcrun simctl launch "$UDID" org.rusty-gui.Gallery
```

The device build emits an **unsigned arm64 application** at `target/ios/device/Gallery.app`. Physical installation and App Store distribution need the app owner's bundle ID, icons, capabilities, entitlements, provisioning, and signing. To integrate a custom app in Xcode, build the matching Rust static archive with the command in `build.sh`, add it and `VideoToolbox.framework` to Link Binary With Libraries, add the Swift sources to the target, and import `Bridge.h` from the bridging header. Set the scene delegate class to the module's `SceneDelegate` in the scene manifest. Leave `SMOKE` undefined for normal app builds.

## The example app

`RUSTY_GUI_APP=phone mobile/ios/build.sh simulator` builds `Pocket.app` from [phone.rs](../../examples/phone.rs): chats, a terminal, a film, pictures and settings. It has an icon, and `pocket://watch` opens it at a page. `Gallery.app` stays the default.

## How it works

- The surface fills the screen. The controller tells Rust how much of it the bars, the camera and the keyboard cover. UIKit supplies logical points and display scale. The surface resizes in place and releases the Rust host at scene disconnection.
- Rust owns widget state, layout, focus and scene generation. The renderer validates [command boundaries](../ABI.md), replays primitives with Core Graphics, and reuses Core Text lines for both measuring and painting. The renderer fetches borrowed RGBA data on a texture miss and decodes accessibility data only when the Rust revision changes. Texture and text caches have bounded retention and are purged on memory warnings. Rust data pointers are borrowed only during synchronous calls.
- UIKit coalesces invalidations. A [display link](https://developer.apple.com/documentation/quartzcore/cadisplaylink/targettimestamp) delivers elapsed time while Rust requests ticks, at 120 Hz where the display has it. It stops during suspension and at rest, and between two blinks of a caret. Reduce Motion changes are forwarded to Rust.
- A [text input](https://developer.apple.com/documentation/uikit/uitextinput) bridge keeps marked text in UIKit while Rust owns committed text. Fingers go to Rust as they are, and `Touch.swift` adds the system's menu for selected text and its magnifier. The surface also routes modifier keys, trackpads, wheel input, hardware shortcuts, and clipboard commands. VoiceOver and Switch Control receive stable accessibility elements with [container-relative frames](https://developer.apple.com/documentation/uikit/uiaccessibilityelement/accessibilityframeincontainerspace).
- A film is an `AVPlayerLayer` behind the surface, which leaves its place clear, so dialogs lie over it. `Films.swift` holds the audio session, the buttons on the lock screen, calls and headphones. Background sound needs the `audio` background mode of `Info.plist`.
- `Files.swift` chooses files and photos, and hands a result to the share sheet or the Files app. The words of `on_save` are kept with the state of the scene.
- To mount another widget, supply an entry point using `export_portable!` as in `examples/portable.rs` and set `IOS_RUST_LIBRARY` to the resulting architecture-specific static archive. Only one portable root can be mounted per UI thread. Custom apps should implement their root's accessibility and IME hooks and forward reduced motion through any theme overrides.

## Verification boundary

`test.sh` creates and deletes a dedicated simulator. Its smoke executable drives the real UIKit host and Rust archive, checks pan versus tap over text fields, texture loading and eviction, text composition, editing, all gallery tabs, list view and image preview with selection restoration, the desktop demo’s pause, resume, takeover, hand-back, stop and restart actions, accessibility enumeration, resizing, suspension and idle rendering, and saves 2× snapshots plus a log under `.private/evidence/`. The scroll measurement covers dispatch, scene generation and 2× offscreen drawing on the simulator. It excludes display presentation and hardware input latency. Before a signed release, profile the actual app on devices and test VoiceOver, hardware and software keyboards, rotation, multitasking, gesture interaction and memory pressure.
