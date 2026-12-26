# Android native host

The sample APK targets Android 16 (API 36), runs on Android 9 (API 28) or newer on arm64-v8a or x86_64, and asks for nothing when it starts. Playing on in the background uses a foreground service for media. It embeds the Rust root widget from [portable.rs](../../examples/portable.rs). There is no WebView or network service.

## Building

On macOS or Linux, install JDK 21, an Android SDK with platform 36, Build Tools 36.0.0, platform-tools, NDK 27.1.12297006, and the Rust target. Set `ANDROID_HOME` and `JAVA_HOME`. Use `ANDROID_NDK_HOME` or `ANDROID_BUILD_TOOLS` to override versions. Install `zip` if needed.

```sh
rustup target add aarch64-linux-android
mobile/android/build.sh
```

For Intel emulators, install the Rust target `x86_64-linux-android` and build with `ANDROID_ABI=x86_64 mobile/android/build.sh`. The default is `arm64-v8a`. These are separate APKs. Use an absolute `ANDROID_OUTPUT` path to keep separate output directories.

The script builds through `scripts/dev.sh`, compiles Java and JNI directly, aligns the library and APK for 16 KiB pages and verifies the signature. The output is `.private/android/gallery.apk`. To link a specific build of the [shared ABI](../ABI.md), set `PORTABLE_ARCHIVE` to its absolute archive path.

Local builds use a disposable debug signing key under `.private/android`. Use a dedicated signing key for distribution. Set `KEYSTORE` to the path of a private keystore, `KEY_ALIAS` to the signing alias and `STORE_PASSWORD` through a secure environment. The script expects matching store and key passwords. Never distribute the sample with the debug signature. Replace the sample package, app label and version information for your product and update the JNI names when moving the Java package.

`RUSTY_GUI_APP=phone mobile/android/build.sh` builds the example app from [phone.rs](../../examples/phone.rs) as `.private/android/phone.apk`: chats, a terminal, a film, pictures and settings. It has an icon, and `pocket://watch` opens it at a page.

## Testing

`mobile/android/test/unit.sh` runs without Android and needs only Java.

Use an isolated emulator with the matching ABI. The test installs the APK, restarts the gallery and exercises both themes and all compact gallery pages. It pauses the demo agent, takes control, taps the simulated desktop and hands control back. It opens an unread thread, switches file layouts and zooms a preview. It also enters text, checks keyboard clearance, scrolls and records Android frame times. It records screenshots under `.private/android`. Specify the target explicitly and keep the device unlocked. Put SDK platform-tools on `PATH`.

```sh
adb devices
python3 mobile/android/smoke.py "$SERIAL" "$AVD_NAME"
adb -s "$SERIAL" shell dumpsys gfxinfo org.rustygui.gallery framestats
# Optional on API 31+ with the local debug APK installed
mobile/android/test/ime.sh "$SERIAL" "$AVD_NAME"
```

For meaningful timing, identify the graphics backend using `adb -s "$SERIAL" shell dumpsys SurfaceFlinger`. Measure scrolling after warmup, resetting counters with `dumpsys gfxinfo org.rustygui.gallery reset`. Check UI work from DrawStart to SyncQueued separately from GPU completion. Compare idle frame counts only with no focused caret or ongoing animation. A real device check is needed for deployment performance.

## Integration

* A single Activity owns a UI-thread Rust instance. Preserve the view when resizing or rotating. Pause stops animation requests and cancels captured gestures. When Android ended the process, the app comes back to the words of `on_save`. What it should know after every start is for `platform::saved`: `GalleryActivity.java` hands the folder of the app to Rust as `HOME`, and an activity of your own needs the same line before `Native.init`.
* Native Canvas consumes a borrowed direct buffer synchronously. Its lifetime ends at the next frame. Android measures text using the same Paint settings used for playback. Cached images are limited to 16 MiB. Canvas uses a fast path for uniform corners.
* The view schedules redraws through Android frame callbacks on input and animation requests, and sleeps between two blinks of a caret. Fingers go to Rust as they are, and `Fingers.java` adds the menu for selected text and the magnifier. The back gesture shows the page below while the finger moves (API 34). A virtual accessibility tree maps Rust IDs to screen bounds and actions. The keyboard bridge supports key events, composing text, commit, deletion and plain-text clipboard operations. Ordinary editors publish surrounding text and UTF-16 selection offsets. Provisional composing text replaces the selection for IME reads. Of a long document it gets the part around the caret. A keyboard can move the caret, select, and take up a word that is there already to correct it. Secure fields and terminals expose no text and disable personalized learning.
* A film plays in a `SurfaceView` behind the surface, which leaves its place clear, so dialogs lie over it. `Films.java` holds the audio focus, the headphones and the media session, and `PlayerService.java` keeps sound going with the screen off.
* `Files.java` chooses files and saves results through the system's own dialogs, so no storage permission is needed.
* For a different app use the same Rust export macro with your root factory. Supply the resulting archive and adapt the sample navigation smoke test. Add required Android permissions explicitly in your app's manifest.
