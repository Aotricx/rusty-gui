//! Portable scene and input bridge for browser, Android, and UIKit hosts.
//! The application and its drawing surfaces belong to the platform UI thread.
mod back;
pub(crate) mod calls;
mod changes;
pub(crate) mod drawing;

/// Enables canvas drawing commands for a browser host that understands them.
#[doc(hidden)]
pub fn enable_canvas_drawings() {
    drawing::ENABLED.set(true);
}
mod exports;
mod scene;
mod touch;
use super::headless::HeadlessHost;
use crate::paint::fine::Sharpness;
use crate::{
    accessibility::{
        AccessibilityNode, announcement_text, terminal_news,
        text_edit::{self, TextEdit},
    },
    input::{TextKind, utf16_to_utf8},
    ipc::{JsonValue, to_json_string},
    scene::reduce::Allowance,
    *,
};
pub use calls::{
    HostMedia, HostRequest, HostWake, Media, Request, connect, set_media, set_requests,
};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fmt::Write,
};
pub use touch::TouchFeel;

/// Wall-clock milliseconds since the Unix epoch.
#[cfg(target_arch = "wasm32")]
pub(crate) fn epoch_ms() -> f64 {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn rg_epoch_ms() -> f64;
    }
    // SAFETY: synchronous clock import, no pointers or callbacks.
    unsafe { rg_epoch_ms() }
}

#[cfg(target_arch = "wasm32")]
/// Whole days since 1970 on the clock of the person.
pub(crate) fn local_days() -> i64 {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn rg_epoch_days() -> f64;
    }
    // SAFETY: synchronous clock import, no pointers or callbacks.
    unsafe { rg_epoch_days() as i64 }
}

/// Most bytes a paste sent in pieces may total.
const PASTE_LIMIT: usize = 16 << 20;
type Textures = HashMap<u32, crate::scene::ImageData>;
type Measure = fn(&str, f32, i32) -> f32;
type Metrics = HashMap<(u32, i32), HashMap<String, f32>>;
thread_local! {
    static MEASURE:Cell<Option<Measure>>=const{Cell::new(None)};
    static CACHE:RefCell<(usize,Metrics)>=RefCell::new((0,HashMap::new()));
    static CLIP:RefCell<Option<Option<String>>>=const{RefCell::new(None)};
    static SOURCE:Cell<InputSource>=const{Cell::new(InputSource::Other)};
    static GESTURE:Cell<bool>=const{Cell::new(false)};
    static QUEUED:RefCell<Option<String>>=const{RefCell::new(None)};
}

/// What the portable host is dispatching right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InputSource {
    /// Not a key or clipboard event from a portable host.
    Other,
    /// A key the person typed, so Ctrl chords are control bytes to a terminal.
    Key,
    /// A clipboard request from a menu or a Cmd shortcut, never a control byte.
    Command,
    /// The copy that comes before a cut. A terminal has nothing that can be cut.
    BeforeCut,
}
pub(crate) fn input_source() -> InputSource {
    SOURCE.get()
}
/// Runs `f` where the person's gesture does not count, for writes a program asked for.
pub(crate) fn without_gesture<R>(f: impl FnOnce() -> R) -> R {
    let gesture = GESTURE.replace(false);
    let slot = CLIP.take();
    let result = f();
    GESTURE.set(gesture);
    CLIP.set(slot);
    result
}
/// Marks one dispatch, restoring the idle state on every way out.
struct Dispatch;
impl Dispatch {
    fn new(source: InputSource, gesture: bool) -> Self {
        SOURCE.set(source);
        GESTURE.set(gesture);
        QUEUED.set(None);
        Self
    }
}
impl Drop for Dispatch {
    fn drop(&mut self) {
        SOURCE.set(InputSource::Other);
        GESTURE.set(false);
    }
}

/// Added to the weight a host receives for [`font::FontRole::Mono`] text.
const MONO: i32 = 1 << 10;
/// Added to the weight a host receives for [`font::FontStyle::Italic`] text.
const ITALIC: i32 = 1 << 11;

/// Registers a synchronous text measurement callback for the current UI thread.
/// Call before constructing widgets, and clear it on teardown or font changes.
///
/// The callback receives the text, the font size and the face: the CSS weight (400 to 700),
/// plus 1024 for monospaced and 2048 for italic text. Measure with the font that draws it.
pub fn set_measure(callback: Option<Measure>) {
    MEASURE.set(callback);
    CACHE.with_borrow_mut(|cache| *cache = (0, HashMap::new()));
}
/// Whether the host draws text itself. Pixels made here then have no font for it.
pub(crate) fn draws_text() -> bool {
    MEASURE.get().is_some()
}
fn weight(w: FontWeight) -> i32 {
    match w {
        FontWeight::Regular => 400,
        FontWeight::Medium => 500,
        FontWeight::SemiBold => 600,
        FontWeight::Bold => 700,
    }
}
/// The weight, role and slant of a run, packed as hosts and the draw stream read them.
pub(crate) fn face(w: FontWeight, role: font::FontRole, slant: font::FontStyle) -> i32 {
    let mono = if role == font::FontRole::Mono {
        MONO
    } else {
        0
    };
    let italic = if slant == font::FontStyle::Italic {
        ITALIC
    } else {
        0
    };
    weight(w) | mono | italic
}
pub(crate) fn width(text: &str, size: f32, w: FontWeight) -> Option<f32> {
    let cb = MEASURE.get()?;
    // Hosts draw the interface or monospaced family, without letter spacing, so both are left out here too.
    let (role, slant, _, _) = font::text_style();
    let key = (size.to_bits(), face(w, role, slant));
    if let Some(width) = CACHE.with_borrow(|(_, fonts)| fonts.get(&key)?.get(text).copied()) {
        return Some(width);
    }
    let n = cb(text, size, key.1);
    if !n.is_finite() || n < 0. {
        return None;
    }
    if text.len() <= 512 {
        CACHE.with_borrow_mut(|(count, fonts)| {
            if *count >= 4096 {
                fonts.clear();
                *count = 0;
            }
            fonts.entry(key).or_default().insert(text.to_owned(), n);
            *count += 1;
        });
    }
    Some(n)
}

/// The stream of a scene of this size, without images of the caller's.
#[cfg(target_arch = "wasm32")]
pub(crate) fn stream(scene: &crate::scene::Scene, size: Size) -> Vec<u8> {
    let mut stream = Vec::new();
    let view = Rect::new(0.0, 0.0, size.width, size.height);
    // How large it will be shown is not known here, so pictures stay whole.
    let whole = (f32::INFINITY, usize::MAX);
    scene::encode(&mut stream, scene, view, None, None, None, whole);
    stream
}

/// Whether a host measures text, whose fonts this side does not have.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn has_host_fonts() -> bool {
    MEASURE.get().is_some()
}

/// Says that the next events come from a pen that presses this hard, from 0 to 1. Less than 0 is
/// no pen.
pub fn pen(pressure: f32) {
    crate::input::set_pen((pressure >= 0.).then_some(pressure));
}

pub(crate) fn read_clipboard() -> Option<Option<String>> {
    CLIP.with_borrow(Clone::clone)
}
/// Takes a clipboard write for the host: inside copy and cut events, and during a press or key
/// the person made, which the host then writes before its gesture ends.
pub(crate) fn write_clipboard(text: &str) -> bool {
    let taken = CLIP.with_borrow_mut(|slot| {
        if let Some(s) = slot {
            *s = Some(text.to_owned());
            true
        } else {
            false
        }
    });
    if !taken && GESTURE.get() {
        QUEUED.set(Some(text.to_owned()));
        return true;
    }
    taken
}
fn key(s: &str) -> Key {
    match s {
        "Enter" => Key::Enter,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "Tab" => Key::Tab,
        "Escape" => Key::Escape,
        "Home" => Key::Home,
        "End" => Key::End,
        "PageUp" => Key::PageUp,
        "PageDown" => Key::PageDown,
        "Insert" => Key::INSERT,
        "ContextMenu" => Key::MENU,
        _ if s.len() > 1 && s.starts_with('F') && s[1..].bytes().all(|b| b.is_ascii_digit()) => {
            s[1..].parse().map_or(Key::Unknown, Key::function)
        }
        _ => s
            .chars()
            .next()
            .filter(|c| c.len_utf8() == s.len())
            .map_or(Key::Unknown, Key::Character),
    }
}
/// A drag over the page. Browsers say what it holds only when it is dropped.
fn dropped(phase: f32, pos: Point, data: &[u8]) -> Event {
    let phase = match phase as i32 {
        0 => DragPhase::Enter,
        1 => DragPhase::Hover,
        2 => DragPhase::Leave,
        _ => DragPhase::Drop,
    };
    let payload = (phase == DragPhase::Drop).then(|| {
        let files = crate::files::picked(data, Some("files"));
        let all = crate::ipc::parse_json(&String::from_utf8_lossy(data)).ok();
        let text = all
            .as_ref()
            .and_then(|all| all.get("text")?.as_str())
            .filter(|text| !text.is_empty());
        match text {
            Some(text) if files.is_empty() => DropPayload::Text(text.into()),
            _ => DropPayload::Picked(files),
        }
    });
    let payload = payload.filter(|p| *p != DropPayload::Picked(vec![]));
    Event::FileDrop {
        phase,
        pos,
        payload,
    }
}
/// How the person set up their system to look, now. It changes while a program runs, as when the
/// evening turns the screen dark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    /// Light text on a dark ground.
    pub dark: bool,
    /// Text size: 1 is the one the system comes with. See [`Theme::with_text_scale`].
    pub text_scale: f32,
    /// More difference between what lies on top of each other.
    pub contrast: bool,
}
/// A widget surface driven by the operating system's display clock.
pub struct PortableHost<W: Widget> {
    /// Shared focus, layout, and event machinery.
    pub host: HeadlessHost<W>,
    dirty: bool,
    stream: Vec<u8>,
    changes: changes::Changes,
    sharpness: Sharpness,
    /// When the last picture was begun.
    drawn: Option<crate::runtime::Instant>,
    textures: Textures,
    /// How much of large pictures each frame may read.
    pixels: usize,
    /// Whether a picture is shown roughly until the next frames.
    unfinished: bool,
    previous_focus: Option<WidgetId>,
    document: Option<crate::input::EditorPart>,
    kind: Option<TextKind>,
    doc_revision: u32,
    editor_session: u32,
    revision: u32,
    access_dirty: bool,
    /// Whether the snapshot also has what can be scrolled to.
    beyond: bool,
    /// The focus ring of the last frame.
    ring: Option<Rect>,
    text: Vec<u8>,
    paste: Vec<u8>,
    paste_refused: bool,
    semantics: String,
    /// The terminal with the keyboard as it was last told, and what came into it.
    terminal: Option<(AccessibilityNode, Vec<String>, usize)>,
    ids: HashMap<WidgetId, u32>,
    next: u32,
    caret: Option<Rect>,
    clip: String,
    preference: super::motion::MotionPreference,
    reduced: fn(&mut W, bool),
    appearance: Option<fn(&mut W, Appearance) -> Theme>,
    save: Option<fn(&mut W) -> String>,
    restore: Option<fn(&mut W, &str)>,
    route: Option<fn(&mut W, &str)>,
    saved: String,
    touch: crate::platform::touch::Touch,
    /// What came of the events of the last finger: 1 taken, 16 copied.
    given: i32,
    safe: Insets,
    keyboard: f32,
    whole: bool,
}
impl<W: Widget> PortableHost<W> {
    /// Creates a pending surface. Set dimensions with [Self::resize] before presentation.
    ///
    /// Work on other threads reaches it through `host.handle()`, a [`WindowHandle`].
    /// For an [`ApplicationHost`] use [`Self::reactive`].
    pub fn new(widget: W, theme: Theme) -> Self {
        let host = HeadlessHost::new(widget, theme.clone(), 1, 1, 1., false);
        host.handle()
            .bind_hosted(std::sync::Arc::new(calls::wake_host));
        Self {
            preference: super::motion::MotionPreference::new(&theme),
            host: host.with_padding(Insets::all(0.)),
            dirty: true,
            stream: vec![],
            changes: changes::Changes::default(),
            sharpness: Sharpness::default(),
            drawn: None,
            textures: HashMap::new(),
            pixels: Allowance::of_a_frame(),
            unfinished: false,
            previous_focus: None,
            document: None,
            kind: None,
            doc_revision: 0,
            editor_session: 0,
            revision: 0,
            access_dirty: true,
            beyond: false,
            ring: None,
            text: vec![],
            paste: vec![],
            paste_refused: false,
            semantics: String::new(),
            terminal: None,
            ids: HashMap::new(),
            next: 1,
            caret: None,
            clip: String::new(),
            reduced: |_, _| {},
            appearance: None,
            save: None,
            restore: None,
            route: None,
            saved: String::new(),
            touch: Default::default(),
            given: 0,
            safe: Insets::ZERO,
            keyboard: 0.,
            whole: false,
        }
    }
    /// Propagates reduced motion into applications with their own themes.
    pub fn on_motion(mut self, callback: fn(&mut W, bool)) -> Self {
        self.reduced = callback;
        self
    }
    /// Follows the light, dark and text size settings of the system. The callback gives them to an
    /// application with a theme of its own, and answers with the theme to use.
    #[must_use]
    pub fn on_appearance(mut self, callback: fn(&mut W, Appearance) -> Theme) -> Self {
        self.appearance = Some(callback);
        self
    }
    /// Keeps the place of the person. A phone ends an app that nobody looks at whenever it needs the
    /// memory, and nobody notices as long as the app opens where it was: the same page, and what
    /// was typed but not sent. `save` puts that into words of its own, up to 64 KiB, and `restore`
    /// gets them before the first frame of the next start.
    ///
    /// The system keeps them unencrypted, so leave out what is secret.
    #[must_use]
    pub fn on_save(mut self, save: fn(&mut W) -> String, restore: fn(&mut W, &str)) -> Self {
        (self.save, self.restore) = (Some(save), Some(restore));
        self
    }
    /// Goes where a link or a notification leads while the application is open already. The words are
    /// those a new start would get as its route. Anybody can make a link, so take them for a place to
    /// show and never for an order.
    #[must_use]
    pub fn on_route(mut self, route: fn(&mut W, &str)) -> Self {
        self.route = Some(route);
        self
    }
    /// Asks the application for the words that bring it back here. Empty without
    /// [`Self::on_save`].
    pub fn save(&mut self) -> &str {
        let widget = &mut self.host.widget;
        self.saved = self.save.map(|save| save(widget)).unwrap_or_default();
        if self.saved.len() > 64 << 10 {
            self.saved.clear();
        }
        &self.saved
    }
    /// What [`Self::save`] answered last.
    pub fn saved(&self) -> &[u8] {
        self.saved.as_bytes()
    }
    /// Lets the application draw on the whole screen, under the status bar and down to the lower
    /// edge. It keeps its controls clear of them with [`safe_area`](crate::overlay::safe_area).
    /// Without this it gets the part between them.
    #[must_use]
    pub fn edge_to_edge(mut self) -> Self {
        self.whole = true;
        self
    }
    /// What the system draws over at each side of the surface, and how much of its lower end the
    /// keyboard covers. The place where a person types stays in sight.
    pub fn insets(&mut self, safe: Insets, keyboard: f32) -> i32 {
        let sides = [safe.top, safe.right, safe.bottom, safe.left, keyboard];
        if !sides.iter().all(|n| n.is_finite() && *n >= 0.) {
            return self.flags();
        }
        if (self.safe, self.keyboard) != (safe, keyboard) {
            let rises = keyboard > self.keyboard;
            if keyboard < self.keyboard {
                self.keyboard_went();
            }
            (self.safe, self.keyboard) = (safe, keyboard);
            let bottom = if keyboard > safe.bottom {
                keyboard
            } else {
                safe.bottom
            };
            let clear = Insets { bottom, ..safe };
            self.host.covered = if self.whole {
                Insets {
                    bottom: if keyboard > safe.bottom { keyboard } else { 0. },
                    ..Insets::ZERO
                }
            } else {
                clear
            };
            self.host.padding = self.host.covered;
            self.dirty = true;
            self.surround();
            if rises {
                self.keep_caret();
            }
        }
        self.flags()
    }
    /// Says which part of the screen is the system's, as each surface has its own.
    fn surround(&self) {
        let bottom = if self.keyboard > self.safe.bottom {
            0.
        } else {
            self.safe.bottom
        };
        crate::overlay::set_keyboard_height((self.keyboard - self.safe.bottom).max(0.));
        crate::overlay::set_safe_area(if self.whole {
            Insets {
                bottom,
                ..self.safe
            }
        } else {
            Insets::ZERO
        });
    }
    /// Limits input storage to one MiB per event. Larger requests return an empty slice.
    pub fn buffer(&mut self, n: usize) -> &mut [u8] {
        self.text.resize(if n <= 1 << 20 { n } else { 0 }, 0);
        &mut self.text
    }
    /// Lookup a zero-copy texture for the current frame only.
    pub fn texture(&self, id: u32) -> Option<&[u8]> {
        self.textures.get(&id).map(|image| image.rgba())
    }
    /// Changes only when the serialized accessibility snapshot changes.
    pub fn access_revision(&self) -> u32 {
        self.revision
    }
    /// Last scene stream, in little-endian portable format v1. Only the commands for
    /// [`Self::areas`] when those are there.
    pub fn data(&self) -> &[u8] {
        self.changes.stream(&self.stream)
    }
    /// Says whether the host keeps its last frame and paints only what is new. Call it before the
    /// first frame, and once more whenever the host lost its canvas: the next frame is whole again.
    pub fn paint_changes(&mut self, on: bool) {
        self.changes.asked = on;
        self.changes.forget();
        self.dirty = true;
    }
    /// The areas of the last frame that are new, as x, y, width and height, one after the other.
    /// Empty when nothing is different, and `None` when all of it has to be painted.
    #[must_use]
    pub fn areas(&self) -> Option<&[f32]> {
        self.changes.areas()
    }
    /// Puts what a scroll away lies outside of its viewport into the snapshot too, marked with
    /// `off`, so that a screen reader can go on to it. A host that asks for it scrolls there with
    /// the wheel.
    pub fn access_beyond(&mut self, on: bool) {
        self.access_dirty |= self.beyond != on;
        self.beyond = on;
    }
    /// UTF-8 accessibility snapshot for the last presented scene.
    pub fn access(&self) -> &[u8] {
        self.semantics.as_bytes()
    }
    /// Committed editor text and UTF-16 selection, available only for eligible fields.
    pub fn document(&self) -> Option<(&str, std::ops::Range<usize>)> {
        self.document
            .as_ref()
            .map(|part| (part.text.as_str(), part.selection.clone()))
    }
    /// What is typed into the focused field: [`TextKind::Secret`] for one that says nothing about
    /// itself. A keyboard chooses its keys and corrections by it.
    pub fn text_kind(&self) -> Option<TextKind> {
        let silent = self.caret.map(|_| TextKind::Secret);
        self.caret.and(self.kind).or(silent)
    }
    /// The document as it is now, which may be newer than the last frame.
    fn part(&mut self) -> Option<crate::input::EditorPart> {
        let base = self.document.as_ref().map_or(0, |part| part.base);
        let query = || {
            self.host.widget.ime_cursor_rect(&self.host.context());
        };
        crate::input::query_editor(base, query).0
    }
    /// Bytes of the document for UTF-16 units of the part that is shared.
    fn bytes_of(&mut self, from: f32, to: f32) -> Option<(WidgetId, std::ops::Range<usize>)> {
        let part = self.part()?;
        let units = from.max(0.) as usize..to.max(from).max(0.) as usize;
        let bytes = utf16_to_utf8(&part.text, units)?;
        Some((part.id, part.base + bytes.start..part.base + bytes.end))
    }
    /// Version of the active input document, including selection.
    pub fn document_revision(&self) -> u32 {
        self.doc_revision
    }
    /// Token for the current editor connection. Zero means no input context.
    pub fn editor_id(&self) -> u32 {
        if self.document.is_some() {
            self.editor_session
        } else {
            0
        }
    }
    /// Last copied text for an OS clipboard write.
    pub fn copied(&self) -> &[u8] {
        self.clip.as_bytes()
    }
    /// Logical insertion point of the focused editor.
    pub fn caret(&self) -> Option<Rect> {
        self.caret
    }
    fn flags(&self) -> i32 {
        let touch = self.touch.needs_tick() || self.unfinished;
        let tick = touch || self.host.is_tick_armed();
        (i32::from(self.dirty) * 2)
            | (i32::from(tick) * 4)
            | (i32::from(self.caret.is_some()) * 8)
            | (i32::from(tick && !touch && self.waits()) * 32)
    }
    /// Whether the next tick can wait: nothing moves, or what moves asked for a slow pace.
    fn waits(&self) -> bool {
        self.host.rests()
            || self
                .host
                .tick_interval_ms()
                .is_some_and(|ms| ms >= Self::SHORTEST_MS)
    }
    /// How many milliseconds a host may wait before the next tick while the flags say 4 and 32:
    /// nothing moves, and what waits asked for no more than this ([`Widget::tick_interval_ms`]).
    /// At least 40 and at most 1000.
    #[must_use]
    pub fn rest_ms(&self) -> i32 {
        const LONG: f32 = 1000.;
        let asked = self.host.tick_interval_ms();
        asked
            .unwrap_or(super::REST_MS)
            .clamp(Self::SHORTEST_MS, LONG) as i32
    }
    /// The shortest pace worth a pause: a browser comes back with the frame after it.
    const SHORTEST_MS: f32 = 40.;
    /// Updates dimensions without replacing the widget tree.
    pub fn resize(&mut self, width: f32, height: f32, scale: f32, compact: bool) -> i32 {
        if ![width, height, scale]
            .iter()
            .all(|n| n.is_finite() && *n > 0.)
        {
            return self.flags();
        }
        let (w, h) = (
            width.round().clamp(1., 16384.) as u32,
            height.round().clamp(1., 16384.) as u32,
        );
        // Where the page of a website ends above the keyboard, only its height tells.
        if compact && self.host.width == w && h > self.host.height {
            self.keyboard_went();
        }
        self.host.width = w;
        self.host.height = h;
        self.host.scale_factor = scale.clamp(1., 4.);
        // A canvas of another size is empty.
        self.changes.forget();
        self.host.compact = compact;
        self.host
            .dispatch(&Event::Resize(Size::new(w as f32, h as f32)));
        self.dirty = true;
        self.flags()
    }
    /// The height the whole application needs at a width, so that a page can give it that and
    /// scroll by itself. It is what the root measures without a limit, and 0 where it has none.
    #[must_use]
    pub fn fit_height(&self, width: f32) -> f32 {
        let edge = self.host.padding;
        let room = Size::new((width - edge.left - edge.right).max(1.), f32::INFINITY);
        let ctx = self.host.context();
        let height = self
            .host
            .widget
            .measure(Constraints::loose(room), &ctx)
            .height;
        if height.is_finite() && height > 0. {
            (height + edge.top + edge.bottom).min(16384.)
        } else {
            0.
        }
    }
    /// Dispatch an ABI v1 event. Flags: handled 1, paint 2, tick 4, text editor 8, 16 when
    /// the widget copied something the host must write to the system clipboard now, and 32 when
    /// the tick may come 80 ms later instead of with the next picture of the display. That is so
    /// while nothing moves and something only waits, as a caret does between two blinks: a
    /// phone then sleeps in between.
    pub fn event(&mut self, kind: i32, x: f32, y: f32, a: f32, b: f32, mods: i32) -> i32 {
        let result = self.receive(kind, x, y, a, b, mods);
        if kind != 0 || self.dirty {
            self.host.stir();
        }
        self.flags() | result & 17
    }
    fn receive(&mut self, kind: i32, x: f32, y: f32, a: f32, b: f32, mods: i32) -> i32 {
        self.surround();
        self.touch_interrupted(kind);
        // After a stall a movement goes on from where it was. What the host was told to wait did
        // pass, though, and a widget that counts it has to hear of it.
        let most = 100.
            + if self.waits() {
                self.rest_ms() as f32
            } else {
                0.
            };
        if kind == 0 {
            self.touch_tick(a.clamp(0., 100.));
        }
        // Kind 29 holds one piece of a large paste, which the following kind 23 completes.
        if kind == 29 {
            self.paste_refused |= self.paste.len() + self.text.len() > PASTE_LIMIT;
            if self.paste_refused {
                self.paste = Vec::new();
            } else {
                self.paste.append(&mut self.text);
            }
            self.text.clear();
            return self.flags();
        }
        // An answer may hold any bytes, and a drop names files beside the pointer.
        if kind == 30 {
            calls::answer(a.max(0.) as u32, x > 0., std::mem::take(&mut self.text));
            return self.deliver(&Event::Wake);
        }
        if kind == 31 {
            let data = std::mem::take(&mut self.text);
            return self.deliver(&dropped(a, Point::new(x, y), &data));
        }
        let mut pieces = std::mem::take(&mut self.paste);
        if std::mem::take(&mut self.paste_refused) && kind == 23 {
            self.text.clear();
            return self.flags();
        }
        if kind == 23 && !pieces.is_empty() {
            pieces.append(&mut self.text);
            self.text = pieces;
        }
        let take = || String::from_utf8_lossy(&self.text).into_owned();
        let text = if self.text.is_empty() {
            String::new()
        } else {
            take()
        };
        self.text.clear();
        if ![x, y, a, b].iter().all(|n| n.is_finite()) {
            return self.flags();
        }
        let modifiers = Modifiers {
            shift: mods & 1 != 0,
            ctrl: mods & 10 != 0,
            alt: mods & 4 != 0,
            meta: mods & 8 != 0,
        };
        let button = match a as i32 {
            1 => MouseButton::Middle,
            2 => MouseButton::Right,
            _ => MouseButton::Left,
        };
        let pos = Point::new(x, y);
        // A copy or cut with Ctrl alone is a typed chord on hosts that turn it into a command.
        let typed = mods & 2 != 0 && mods & 9 == 0;
        let source = match kind {
            7 => InputSource::Key,
            24 if a > 0. => InputSource::BeforeCut,
            24 | 25 if typed => InputSource::Key,
            23..=25 => InputSource::Command,
            _ => InputSource::Other,
        };
        let dispatch = Dispatch::new(source, matches!(kind, 2 | 3 | 7 | 16 | 19));
        let r = match kind {
            28 => {
                let sent = self.host.pump_wakes().unwrap_or(EventResponse::IGNORED);
                sent.merge(self.host.dispatch(&Event::Tick { dt_ms: 0. }))
            }
            0 => self
                .host
                .step_tick(a.clamp(0., most))
                .unwrap_or(EventResponse::IGNORED),
            16 | 17 | 21 | 26 | 27 => {
                let Some((&id, _)) = self.ids.iter().find(|(_, n)| **n == a as u32) else {
                    return self.flags();
                };
                let action = match kind {
                    16 => AccessAction::Press,
                    17 => AccessAction::SetValueText(text),
                    26 => AccessAction::Increment,
                    27 => AccessAction::Decrement,
                    _ => AccessAction::Focus,
                };
                self.access_dirty = true;
                self.host.perform_accessibility_action(id, &action)
            }
            37 => {
                if let Some(route) = self.route {
                    route(&mut self.host.widget, &text);
                }
                // It goes there now, and not with whatever happens next.
                EventResponse::HANDLED_REPAINT.merge(self.host.dispatch(&Event::Wake))
            }
            36 => {
                if let Some(restore) = self.restore {
                    restore(&mut self.host.widget, &text);
                }
                EventResponse::HANDLED_REPAINT
            }
            35 => self.go_back(match a as i32 {
                0 => BackPhase::Began,
                1 => BackPhase::Moved(b.clamp(0., 1.)),
                2 => BackPhase::Cancelled,
                _ => BackPhase::Done,
            }),
            33 => {
                let now = Appearance {
                    dark: a != 0.,
                    text_scale: if b > 0. { b.clamp(0.5, 4.) } else { 1. },
                    contrast: x != 0.,
                };
                if let Some(follow) = self.appearance {
                    let reduced = self.host.theme.motion.reduced;
                    self.host.theme = follow(&mut self.host.widget, now);
                    self.host.theme.motion.reduced |= reduced;
                }
                EventResponse::HANDLED_REPAINT
            }
            34 => {
                let Some((id, bytes)) = self.bytes_of(x, y) else {
                    return self.flags();
                };
                let steps = vec![TextEdit::Select(bytes)];
                let sent = text_edit::deliver(id, steps, |event| self.host.dispatch(event));
                sent.0.merge(EventResponse::HANDLED_REPAINT)
            }
            20 => {
                let changed = self.preference.apply(&mut self.host.theme, a != 0.);
                (self.reduced)(&mut self.host.widget, self.host.theme.motion.reduced);
                // Re-evaluate active animation demand immediately, but don't lay out
                // an unmounted surface at the placeholder size during rg_init.
                if changed && self.host.current_layout().is_some() {
                    self.host
                        .dispatch(&Event::Tick { dt_ms: 0. })
                        .merge(EventResponse::HANDLED_REPAINT)
                } else {
                    EventResponse::HANDLED_REPAINT
                }
            }
            _ => {
                let event = match kind {
                    1 => Event::PointerMove(pos),
                    2 => Event::PointerDown {
                        pos,
                        button,
                        modifiers,
                    },
                    3 => Event::PointerUp {
                        pos,
                        button,
                        modifiers,
                    },
                    4 => Event::Scroll {
                        pos,
                        delta_x: a,
                        delta_y: b,
                        modifiers,
                    },
                    5 | 6 => Event::ScrollPhase {
                        pos,
                        phase: if kind == 5 {
                            ScrollPhase::Began
                        } else {
                            ScrollPhase::Ended
                        },
                    },
                    7 => Event::KeyDown {
                        key: key(&text),
                        modifiers,
                        keypad: mods & 16 != 0,
                    },
                    8 => Event::KeyUp {
                        key: key(&text),
                        modifiers,
                    },
                    9 => Event::TextInput(text),
                    10 => Event::Ime(ImeEvent::Start),
                    11 => {
                        // `b` is where the caret stands in the text, counted from 1. 0 is the end.
                        let at = (b as usize).checked_sub(1);
                        Event::Ime(ImeEvent::Preedit {
                            selection: at.and_then(|at| utf16_to_utf8(&text, at..at)),
                            text,
                            replacement: None,
                        })
                    }
                    12 => {
                        // With `a` 1 the text goes in place of `x..y`, as when a word is corrected.
                        let place = (a == 1.).then(|| self.bytes_of(x, y));
                        let Some(replacement) = place.map_or(Some(None), |r| r.map(Some)) else {
                            return self.flags();
                        };
                        Event::Ime(ImeEvent::Commit {
                            text,
                            replacement: replacement.map(|(_, bytes)| bytes),
                        })
                    }
                    13 => Event::Ime(ImeEvent::Cancel),
                    14 => Event::FocusLost,
                    15 => Event::FocusGained,
                    18 => Event::ContextMenu { pos },
                    32 => Event::LongPress { pos },
                    19 => Event::MultiClick {
                        pos,
                        button,
                        count: b as u8,
                        modifiers,
                    },
                    22 => Event::Magnify { pos, delta: a },
                    23..=25 => {
                        self.clip.clear();
                        CLIP.with_borrow_mut(|slot| *slot = Some((kind == 23).then_some(text)));
                        Event::KeyDown {
                            keypad: false,
                            key: Key::Character(match kind {
                                23 => 'v',
                                24 => 'c',
                                _ => 'x',
                            }),
                            modifiers: Modifiers {
                                ctrl: true,
                                // A typed chord is Control alone, on every build target.
                                meta: cfg!(target_os = "macos") && source != InputSource::Key,
                                ..Default::default()
                            },
                        }
                    }
                    _ => return self.flags(),
                };
                let mut response = self.host.dispatch(&event);
                if kind == 32 && !response.handled {
                    // As on every other system: a long press nobody takes is a right click.
                    response = response.merge(self.host.dispatch(&Event::ContextMenu { pos }));
                }
                if (23..=25).contains(&kind) {
                    let content = CLIP.take().flatten();
                    if kind != 23 {
                        self.clip = content.unwrap_or_default();
                    }
                }
                response
            }
        };
        drop(dispatch);
        let copied = QUEUED.take();
        let wrote = copied.is_some();
        if let Some(text) = copied {
            self.clip = text;
        }
        self.dirty |=
            r.needs_repaint || r.request_focus || r.release_focus || kind == 14 || kind == 15;
        self.flags() | i32::from(r.handled) | (i32::from(wrote) * 16)
    }
    fn deliver(&mut self, event: &Event) -> i32 {
        let r = self.host.dispatch(event);
        self.dirty |= r.needs_repaint || r.request_focus || r.release_focus;
        self.flags() | i32::from(r.handled)
    }
    /// Produces at most one frame per call and skips idle work entirely.
    pub fn frame(&mut self) -> i32 {
        if !self.dirty {
            return self.flags();
        }
        self.surround();
        let started = crate::runtime::Instant::now();
        let last = self.drawn.replace(started);
        let gap = last.map_or(0., |last| {
            started.saturating_duration_since(last).as_secs_f32() * 1000.
        });
        crate::input::marks::set_color(None);
        let (((scene, changed), ring), marks) =
            crate::input::marks::with_bars(self.touch.bars(), || {
                crate::input::marks::collect(|| {
                    crate::input::ring::of(|| {
                        let host = &mut self.host;
                        self.sharpness.paint(|| host.record_with_changes())
                    })
                })
            });
        let above = self.touch_over(marks);
        let view = self.host.viewport();
        self.unfinished = scene::encode(
            &mut self.stream,
            &scene,
            view,
            Some(&mut self.textures),
            self.touch.over().as_ref(),
            above.as_ref(),
            (self.host.scale_factor, self.pixels),
        );
        self.changes.follow(&self.stream, view);
        let previous_caret = self.caret;
        self.caret = None;
        let base = self.document.as_ref().map_or(0, |part| part.base);
        let (document, kind) = crate::input::query_editor(base, || {
            if self.host.focused.is_some() {
                self.caret = self.host.widget.ime_cursor_rect(&self.host.context());
            }
        });
        self.kind = kind;
        let document = document.filter(|_| self.caret.is_some());
        let other = self.document.as_ref().map(|d| d.id) != document.as_ref().map(|d| d.id);
        if other {
            // The keyboard drops what it composed when it sees the new session.
            self.host.input.composing = None;
        }
        if std::mem::take(&mut self.host.input.outdated) || other {
            self.editor_session = self.editor_session.wrapping_add(1).max(1);
        }
        if self.document != document {
            self.doc_revision = self.doc_revision.wrapping_add(1);
            self.document = document;
        }
        if changed
            || self.access_dirty
            || self.previous_focus != self.host.focused
            || self.caret != previous_caret
            || self.ring != ring
        {
            self.ring = ring;
            let previous = std::mem::take(&mut self.semantics);
            self.snapshot();
            if previous != self.semantics {
                self.revision = self.revision.wrapping_add(1);
            }
            self.previous_focus = self.host.focused;
            self.access_dirty = false;
        }
        let took = started.elapsed().as_secs_f32() * 1000.;
        let moves = self.host.is_tick_armed() || self.host.captured().is_some();
        self.dirty = self.unfinished | self.sharpness.told(took, gap, moves);
        self.flags() | 2
    }
    fn snapshot(&mut self) {
        let Some(layout) = self.host.current_layout() else {
            return;
        };
        let ringed = self.ring.filter(|_| self.caret.is_none());
        let focused = super::HostInput::ringed(layout, ringed).or(self.host.focused);
        let tree = AccessibilityTree::from_layout(layout, focused);
        let view = self.host.viewport();
        let s = &mut self.semantics;
        s.clear();
        s.push('[');
        let old = std::mem::take(&mut self.ids);
        let mut hushed = HashSet::new();
        hush(&tree.root, &mut hushed);
        // Nodes in reading order, each with the published one around it.
        let mut nodes = vec![(&tree.root, None)];
        while let Some((n, parent)) = nodes.pop() {
            let shown = n.viewport.map_or(Some(view), |v| v.intersection(&view));
            let part = shown.and_then(|shown| n.bounds.intersection(&shown));
            let place = part.or_else(|| {
                // A sliding tab strip is one navigation control. Keep even its
                // distant destinations addressable by ID while the row is visible.
                if n.access_role == AccessRole::Tab
                    && n.viewport.is_some()
                    && shown.is_some_and(|v| n.bounds.y < v.bottom() && n.bounds.bottom() > v.y)
                {
                    return Some(n.bounds);
                }
                let v = n.viewport.filter(|_| self.beyond)?;
                let near = v.inflate(v.width.max(v.height));
                n.bounds.overlaps(&near, 0.).then_some(n.bounds)
            });
            let Some(r) = place.filter(|_| !n.states.hidden) else {
                nodes.extend(n.children.iter().rev().map(|c| (c, parent)));
                continue;
            };
            let id = old.get(&n.id).copied().unwrap_or_else(|| {
                let id = self.next;
                self.next += 1;
                id
            });
            self.ids.insert(n.id, id);
            nodes.extend(n.children.iter().rev().map(|c| (c, Some(id))));
            let focused = n.focused
                || self.caret.is_some_and(|c| {
                    n.bounds.contains(c.center())
                        && matches!(
                            n.access_role,
                            AccessRole::TextBox
                                | AccessRole::MultilineTextBox
                                | AccessRole::SearchBox
                                | AccessRole::ComboBox
                        )
                });
            let quote = |s: String| to_json_string(&JsonValue::String(s));
            if s.len() > 1 {
                s.push(',');
            }
            let _ = write!(
                s,
                r#"{{"id":{id},"role":"{:?}","label":{},"x":{},"y":{},"w":{},"h":{},"disabled":{},"interactive":{},"focused":{},"value":{}"#,
                n.access_role,
                quote(n.label.clone()),
                r.x,
                r.y,
                r.width,
                r.height,
                n.states.disabled,
                n.interactive,
                focused,
                quote(
                    n.value
                        .as_ref()
                        .map(AccessValue::display)
                        .unwrap_or_default()
                )
            );
            if let Some(parent) = parent {
                let _ = write!(s, ",\"in\":{parent}");
            }
            if part.is_none() {
                s.push_str(",\"off\":true");
            }
            if let Some(v) = n.viewport.filter(|_| self.beyond) {
                let _ = write!(s, ",\"view\":[{},{},{},{}]", v.x, v.y, v.width, v.height);
            }
            for (key, text) in [
                ("description", &n.description),
                ("keys", &n.shortcut),
                ("hint", &n.placeholder),
            ] {
                if let Some(text) = text {
                    let _ = write!(s, ",\"{key}\":{}", quote(text.clone()));
                }
            }
            for (key, on) in [
                ("readonly", n.states.read_only),
                ("required", n.states.required),
                ("invalid", n.states.invalid),
                ("secret", n.states.protected),
            ] {
                if on {
                    let _ = write!(s, ",\"{key}\":true");
                }
            }
            let sort = n.sort.and_then(|sort| match sort {
                AccessSort::None => None,
                AccessSort::Ascending => Some("ascending"),
                AccessSort::Descending => Some("descending"),
                AccessSort::Other => Some("other"),
            });
            if let Some(sort) = sort {
                let _ = write!(s, ",\"sort\":\"{sort}\"");
            }
            if let Some(level) = n.level {
                let _ = write!(s, ",\"level\":{level}");
            }
            if let Some((place, count)) = n.place {
                let _ = write!(s, ",\"place\":[{place},{count}]");
            }
            let live = match n.live {
                LivePoliteness::Off => None,
                LivePoliteness::Polite => Some("polite"),
                LivePoliteness::Assertive => Some("assertive"),
            };
            if let Some(live) = live {
                let news = quote(announcement_text(n));
                let _ = write!(s, ",\"live\":\"{live}\",\"news\":{news}");
            }
            if n.access_role == AccessRole::Terminal && n.focused {
                let before = self.terminal.take().filter(|(old, ..)| old.id == n.id);
                let (mut lines, mut count) = (Vec::new(), 0);
                if let Some((old, told, so_far)) = before {
                    (lines, count) = (told, so_far);
                    let news = terminal_news(&old, n).unwrap_or_default();
                    lines.extend(news.lines().map(str::to_owned));
                    count += news.lines().count();
                    lines.drain(..lines.len().saturating_sub(NEWS_LINES));
                }
                // A page takes the last snapshot only, so it counts which lines it had.
                let news = quote(lines.join("\n"));
                let _ = write!(s, ",\"printed\":{count},\"news\":{news}");
                self.terminal = Some((n.clone(), lines, count));
            }
            if hushed.contains(&n.id) {
                s.push_str(",\"hush\":true");
            }
            if let Some(kind) = &n.role_description {
                let _ = write!(s, ",\"kind\":{}", quote(kind.clone()));
            }
            for (key, value) in [("checked", n.states.checked), ("pressed", n.states.pressed)] {
                if let Some(v) = value {
                    let v = match v {
                        Toggled::True => "true",
                        Toggled::False => "false",
                        Toggled::Mixed => "\"mixed\"",
                    };
                    let _ = write!(s, ",\"{key}\":{v}");
                }
            }
            if let Some(AccessValue::Number { now, min, max, .. }) = &n.value {
                if now.is_finite() && min.is_finite() && max.is_finite() {
                    let _ = write!(s, ",\"now\":{now},\"min\":{min},\"max\":{max}");
                }
            }
            for (key, value) in [
                ("selected", n.states.selected),
                ("expanded", n.states.expanded),
            ] {
                if let Some(v) = value {
                    let _ = write!(s, ",\"{key}\":{v}");
                }
            }
            s.push('}');
        }
        s.push(']');
    }
}

/// How many lines of a program's output a page is told at most, the newest ones.
const NEWS_LINES: usize = 20;

/// Whether a text says more than the links and other parts in it, or a group or picture was given
/// a name with words that nothing in it says, such as who wrote a message or the numbers on a card.
fn tells(node: &AccessibilityNode) -> bool {
    match node.access_role {
        AccessRole::StaticText | AccessRole::Heading(_) => {
            let mut rest = node.label.clone();
            for part in &node.children {
                rest = rest.replacen(&part.label, "", 1);
            }
            rest.chars().any(char::is_alphanumeric)
        }
        AccessRole::Group | AccessRole::ScrollArea | AccessRole::Image => {
            let mut heard = HashSet::new();
            let mut parts: Vec<_> = node.children.iter().collect();
            while let Some(part) = parts.pop() {
                parts.extend(&part.children);
                let value = part.value.as_ref().map(AccessValue::display);
                let said = [Some(&part.label), part.description.as_ref(), value.as_ref()];
                for text in said.into_iter().flatten() {
                    heard.extend(words(text).map(str::to_owned));
                }
            }
            words(&node.label).any(|word| !heard.contains(word))
        }
        _ => false,
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// Finds what a person who goes from one thing to the next would hear twice: what only holds other
/// things, and words that repeat the name of what they are in.
fn hush(node: &AccessibilityNode, hushed: &mut HashSet<WidgetId>) {
    let holder = |n: &AccessibilityNode| {
        use AccessRole::*;
        !n.interactive
            || matches!(
                n.access_role,
                TabList
                    | ListBox
                    | List
                    | Menu
                    | MenuBar
                    | RadioGroup
                    | Tree
                    | Table
                    | Toolbar
                    | ScrollArea
            )
    };
    let silent = |n: &AccessibilityNode| n.value.is_none() && n.description.is_none();
    let echo = |c: &AccessibilityNode| {
        holder(c)
            && silent(c)
            && c.children.is_empty()
            && (c.label == node.label || c.label.is_empty())
    };
    if node.children.iter().all(echo) {
        hushed.extend(node.children.iter().map(|c| c.id));
    } else if holder(node) && silent(node) && !tells(node) {
        hushed.insert(node.id);
    }
    for child in &node.children {
        hush(child, hushed);
    }
}

impl<A: crate::runtime::Application> PortableHost<crate::runtime::ApplicationHost<A>> {
    /// A surface for a reactive application. What its tasks and subscriptions finish on other threads
    /// is shown at once, also while nobody touches the screen.
    pub fn reactive(app: crate::runtime::ApplicationHost<A>, theme: Theme) -> Self {
        let this = Self::new(app, theme);
        // A browser has one thread, and the driver already asks the page for its next turn.
        if cfg!(not(target_arch = "wasm32")) {
            let handle = this.host.handle();
            this.host.widget.set_wake_hook(move || {
                handle.wake();
            });
        }
        this
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn now_ms() -> f64 {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn rg_now_ms() -> f64;
    }
    // SAFETY: a synchronous, argument-free monotonic clock import.
    unsafe { rg_now_ms() }
}
#[cfg(target_arch = "wasm32")]
pub(crate) fn wake_after(delay_ms: f64) {
    #[link(wasm_import_module = "env")]
    unsafe extern "C" {
        fn rg_wake_after(delay: f64);
    }
    // SAFETY: schedules a later wake, never calls back synchronously.
    unsafe { rg_wake_after(delay_ms) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_large_photo_on_a_page_becomes_sharp_within_some_frames_and_then_rests() {
        let photo = crate::scene::ImageData::from_solid(400, 300, Color::rgb(200, 100, 50));
        let photo = std::sync::Arc::new(photo);
        let mut host = PortableHost::new(Image::new(photo.clone()), Theme::default_light());
        host.pixels = 40_000;
        host.resize(100., 75., 1., false);
        let mut drawn = 0;
        while host.event(0, 0., 0., 16., 0., 0) & 2 != 0 {
            assert!(host.frame() & 2 != 0);
            assert!(host.textures.values().all(|image| image.width() <= 100));
            drawn += 1;
            assert!(drawn < 10, "it never rests");
        }
        assert_eq!(drawn, 3);
        assert_eq!(host.flags() & 6, 0);
        let shown: Vec<_> = host.textures.values().map(|i| i.texture_id()).collect();
        assert_eq!(shown, [photo.sized(100., 75.).texture_id()]);
    }
}
