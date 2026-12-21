//! Synthesised keyboard and pointer input for desktop control.
//!
//! [`Input`] drives an [`InputBackend`] (the operating system's input injection API, or a
//! recording fake in tests) and adds what a controller needs on top of the raw events:
//! clicks with click counts, drags that always release the button, key combinations such as
//! `cmd+shift+a`, arbitrary Unicode typing, and held-state tracking so that dropping the
//! [`Input`] (or calling [`Input::release_all`]) never leaves a button or key stuck down.
//!
//! | Platform | Backend |
//! |---|---|
//! | macOS | `CGEvent` posted to the HID event tap; needs the Accessibility permission ([`accessibility_trusted`]) |
//! | Linux, X11 | XTest through run-time loaded `libX11` and `libXtst`; text through a temporarily remapped spare keycode |
//! | Linux, Wayland | a `/dev/uinput` virtual keyboard and pointer (text limited to US keyboard characters) |
//! | Windows | `SendInput` (absolute virtual-desktop pointer, `KEYEVENTF_UNICODE` text) |
//!
//! Coordinates are screen coordinates in the platform's native unit: points on macOS, pixels
//! elsewhere. Scroll amounts are in lines; positive `dy` scrolls the content down (the view
//! moves toward the end), positive `dx` scrolls right.
//!
//! The clipboard is not part of this module: use [`SystemClipboard`](crate::clipboard::SystemClipboard).

use crate::event::{Modifiers, MouseButton};
use crate::geometry::Point;
use std::fmt;
use std::time::Duration;

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) mod dl;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod uinput;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11;

#[cfg(target_os = "macos")]
pub use macos::{accessibility_trusted, request_accessibility_trust};

/// Whether this process may inject input. Always `true` where the OS has no such grant.
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn accessibility_trusted() -> bool {
    true
}

/// Asks for the input-control grant. Where the OS has no such grant this is the same as
/// [`accessibility_trusted`].
#[cfg(not(target_os = "macos"))]
#[must_use]
pub fn request_accessibility_trust() -> bool {
    true
}

/// Why input could not be synthesised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SynthError {
    /// The OS refuses input injection until the owner grants a permission; the text names it.
    PermissionDenied(String),
    /// No injection mechanism exists here (no display server, missing library, no device).
    Unavailable(String),
    /// The request cannot be expressed (unknown key name, character the backend cannot type).
    Invalid(String),
    /// The OS accepted the request but reported a failure.
    Failed(String),
}

impl fmt::Display for SynthError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied(m) => write!(f, "input permission denied: {m}"),
            Self::Unavailable(m) => write!(f, "input unavailable: {m}"),
            Self::Invalid(m) => write!(f, "invalid input: {m}"),
            Self::Failed(m) => write!(f, "input failed: {m}"),
        }
    }
}

impl std::error::Error for SynthError {}

/// A key that is not a printable character.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NamedKey {
    /// Return / Enter.
    Return,
    /// Tab.
    Tab,
    /// Space bar.
    Space,
    /// Backspace (delete backward).
    Backspace,
    /// Forward delete.
    ForwardDelete,
    /// Escape.
    Escape,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Home.
    Home,
    /// End.
    End,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// Function key `F1` to `F12`.
    F(u8),
}

/// A physical key on a US keyboard layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    /// The key that produces this unshifted ASCII letter, digit or punctuation character.
    Char(char),
    /// A non-printing key.
    Named(NamedKey),
}

/// A modifier key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modifier {
    /// Shift.
    Shift,
    /// Control.
    Ctrl,
    /// Alt / Option.
    Alt,
    /// Command (macOS) / Windows / Super.
    Meta,
}

impl Modifier {
    const ORDER: [Self; 4] = [Self::Meta, Self::Ctrl, Self::Alt, Self::Shift];

    /// The modifiers set in `mods`, in the order they are pressed.
    #[must_use]
    pub fn from_flags(mods: Modifiers) -> Vec<Self> {
        Self::ORDER
            .into_iter()
            .filter(|m| match m {
                Self::Shift => mods.shift,
                Self::Ctrl => mods.ctrl,
                Self::Alt => mods.alt,
                Self::Meta => mods.meta,
            })
            .collect()
    }
}

/// A key press with modifiers, such as `cmd+shift+a` or `ctrl+f5`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Combo {
    /// Modifiers held while the key is pressed.
    pub modifiers: Vec<Modifier>,
    /// The key itself; `None` presses only the modifiers.
    pub key: Option<KeyCode>,
}

impl Combo {
    /// Parses a `+` separated combination. Names are case-insensitive:
    /// `cmd`/`command`/`meta`/`super`/`win`, `shift`, `alt`/`option`, `ctrl`/`control`, one
    /// printable ASCII character or one of `return`/`enter`, `tab`, `space`,
    /// `backspace`/`delete`, `forwarddelete`, `escape`/`esc`, `left`, `right`, `up`, `down`,
    /// `home`, `end`, `pageup`, `pagedown`, `f1`..`f12`. A lone `+` key is written `plus`.
    pub fn parse(text: &str) -> Result<Self, SynthError> {
        let mut modifiers = Vec::new();
        let mut key = None;
        for raw in text.split('+') {
            let name = raw.trim().to_lowercase();
            let modifier = match name.as_str() {
                "cmd" | "command" | "meta" | "super" | "win" => Some(Modifier::Meta),
                "shift" => Some(Modifier::Shift),
                "alt" | "option" => Some(Modifier::Alt),
                "ctrl" | "control" => Some(Modifier::Ctrl),
                _ => None,
            };
            if let Some(m) = modifier {
                if !modifiers.contains(&m) {
                    modifiers.push(m);
                }
                continue;
            }
            let code = KeyCode::from_name(&name)
                .ok_or_else(|| SynthError::Invalid(format!("unknown key {raw:?}")))?;
            if key.replace(code).is_some() {
                return Err(SynthError::Invalid(format!(
                    "press one key at a time with modifiers: {text}"
                )));
            }
        }
        modifiers.sort_by_key(|m| Modifier::ORDER.iter().position(|o| o == m));
        Ok(Self { modifiers, key })
    }
}

impl KeyCode {
    /// Resolves a key name as accepted by [`Combo::parse`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        let named = match name {
            "return" | "enter" => NamedKey::Return,
            "tab" => NamedKey::Tab,
            "space" => NamedKey::Space,
            "backspace" | "delete" => NamedKey::Backspace,
            "forwarddelete" => NamedKey::ForwardDelete,
            "escape" | "esc" => NamedKey::Escape,
            "left" => NamedKey::Left,
            "right" => NamedKey::Right,
            "up" => NamedKey::Up,
            "down" => NamedKey::Down,
            "home" => NamedKey::Home,
            "end" => NamedKey::End,
            "pageup" => NamedKey::PageUp,
            "pagedown" => NamedKey::PageDown,
            "plus" => return Some(Self::Char('+')),
            _ => {
                if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
                    return (1..=12).contains(&n).then_some(Self::Named(NamedKey::F(n)));
                }
                let mut chars = name.chars();
                return match (chars.next(), chars.next()) {
                    (Some(c), None) if c.is_ascii_graphic() => Some(Self::Char(c)),
                    _ => None,
                };
            }
        };
        Some(Self::Named(named))
    }

    /// The key a logical [`Key`](crate::event::Key) event refers to, when it names one.
    #[must_use]
    pub fn from_key(key: crate::event::Key) -> Option<Self> {
        use crate::event::Key;
        Some(Self::Named(match key {
            Key::Backspace => NamedKey::Backspace,
            Key::Delete => NamedKey::ForwardDelete,
            Key::Enter => NamedKey::Return,
            Key::Escape => NamedKey::Escape,
            Key::Tab => NamedKey::Tab,
            Key::Home => NamedKey::Home,
            Key::End => NamedKey::End,
            Key::PageUp => NamedKey::PageUp,
            Key::PageDown => NamedKey::PageDown,
            Key::ArrowLeft => NamedKey::Left,
            Key::ArrowRight => NamedKey::Right,
            Key::ArrowUp => NamedKey::Up,
            Key::ArrowDown => NamedKey::Down,
            Key::Character(' ') => NamedKey::Space,
            Key::Character(c) if c.is_ascii_graphic() => {
                return Some(Self::Char(c.to_ascii_lowercase()));
            }
            _ => return None,
        }))
    }
}

/// One step of typing a string: a run of text, or a key for characters typed as key presses.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextPart {
    /// Characters entered as text.
    Text(String),
    /// A key pressed for a newline or tab.
    Key(NamedKey),
}

/// Most characters sent to the backend in one [`InputBackend::text`] call.
pub const TEXT_CHUNK: usize = 16;

/// Splits `text` into runs of at most [`TEXT_CHUNK`] characters, turning line breaks into
/// Return and tabs into Tab. `\r\n` is one Return.
#[must_use]
pub fn split_text(text: &str) -> Vec<TextPart> {
    let mut parts = Vec::new();
    let mut run = String::new();
    let mut count = 0;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let key = match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                Some(NamedKey::Return)
            }
            '\n' => Some(NamedKey::Return),
            '\t' => Some(NamedKey::Tab),
            _ => None,
        };
        if let Some(key) = key {
            if !run.is_empty() {
                parts.push(TextPart::Text(std::mem::take(&mut run)));
                count = 0;
            }
            parts.push(TextPart::Key(key));
            continue;
        }
        run.push(c);
        count += 1;
        if count == TEXT_CHUNK {
            parts.push(TextPart::Text(std::mem::take(&mut run)));
            count = 0;
        }
    }
    if !run.is_empty() {
        parts.push(TextPart::Text(run));
    }
    parts
}

/// The raw operations an operating system's input injection offers.
pub trait InputBackend {
    /// Moves the pointer to `to`. `held` is the button currently held, so backends that
    /// distinguish drag events can report them.
    fn pointer_move(&mut self, to: Point, held: Option<MouseButton>) -> Result<(), SynthError>;
    /// Presses or releases `button` at `at`. `count` is the click number (1, 2, 3).
    fn button(
        &mut self,
        button: MouseButton,
        down: bool,
        at: Point,
        count: u8,
    ) -> Result<(), SynthError>;
    /// Scrolls by whole lines; positive `dy` scrolls down, positive `dx` scrolls right.
    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), SynthError>;
    /// Presses or releases a modifier key.
    fn modifier(&mut self, modifier: Modifier, down: bool) -> Result<(), SynthError>;
    /// Presses or releases a key. Modifier state is whatever [`Self::modifier`] last set.
    fn key(&mut self, key: KeyCode, down: bool) -> Result<(), SynthError>;
    /// Types `text` (at most [`TEXT_CHUNK`] characters, no line breaks or tabs).
    fn text(&mut self, text: &str) -> Result<(), SynthError>;
}

// Requests can come from a remote controller, so every number is bounded on the way in.
/// Most lines one scroll moves in each direction.
const MAX_SCROLL_LINES: i32 = 100;
/// Farthest coordinate from the origin.
const MAX_COORDINATE: f32 = 1_000_000.;
/// Highest click count (a triple click).
const MAX_CLICKS: u8 = 3;
/// Most moves in one drag.
const MAX_DRAG_STEPS: u32 = 1_000;
/// Longest text typed in one call, in bytes.
const MAX_TEXT_BYTES: usize = 64 * 1024;
/// Longest pause between events.
const MAX_PAUSE: Duration = Duration::from_secs(1);

fn bounded(point: Point) -> Result<Point, SynthError> {
    if !(point.x.is_finite() && point.y.is_finite()) {
        return Err(SynthError::Invalid("coordinates must be numbers".into()));
    }
    Ok(Point::new(
        point.x.clamp(-MAX_COORDINATE, MAX_COORDINATE),
        point.y.clamp(-MAX_COORDINATE, MAX_COORDINATE),
    ))
}

/// Synthesised input with composite gestures and stuck-input protection.
pub struct Input<B: InputBackend> {
    backend: B,
    pointer: Point,
    buttons: Vec<MouseButton>,
    keys: Vec<KeyCode>,
    modifiers: Vec<Modifier>,
    pause: Duration,
}

/// The platform's input backend.
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    all(unix, not(target_os = "macos"))
))]
pub type SystemBackend = system::Backend;

#[cfg(target_os = "macos")]
mod system {
    pub(super) use super::macos::Backend;
}
#[cfg(target_os = "windows")]
mod system {
    pub(super) use super::windows::Backend;
}
#[cfg(all(unix, not(target_os = "macos")))]
mod system {
    pub(super) use super::linux::Backend;
}

/// Input injected into the running desktop.
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    all(unix, not(target_os = "macos"))
))]
pub type SystemInput = Input<SystemBackend>;

#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    all(unix, not(target_os = "macos"))
))]
impl SystemInput {
    /// Connects to the platform's input injection. Fails with
    /// [`SynthError::PermissionDenied`] or [`SynthError::Unavailable`] saying what to grant
    /// or install.
    pub fn system() -> Result<Self, SynthError> {
        Ok(Self::new(SystemBackend::connect()?))
    }
}

impl<B: InputBackend> Input<B> {
    /// Wraps `backend`. Gestures pause 10 ms between steps; see [`Self::with_pause`].
    #[must_use]
    pub fn new(backend: B) -> Self {
        Self {
            backend,
            pointer: Point::new(0., 0.),
            buttons: Vec::new(),
            keys: Vec::new(),
            modifiers: Vec::new(),
            pause: Duration::from_millis(10),
        }
    }

    /// Sets the pause between the steps of a gesture (applications need a moment to see a
    /// press before its release).
    #[must_use]
    pub fn with_pause(mut self, pause: Duration) -> Self {
        self.pause = pause.min(MAX_PAUSE);
        self
    }

    /// The backend.
    pub fn backend(&self) -> &B {
        &self.backend
    }

    /// Where the pointer was last moved.
    pub fn pointer(&self) -> Point {
        self.pointer
    }

    /// Whether any button, key or modifier is currently held down by this value.
    pub fn is_holding(&self) -> bool {
        !(self.buttons.is_empty() && self.keys.is_empty() && self.modifiers.is_empty())
    }

    fn wait(&self) {
        if !self.pause.is_zero() {
            std::thread::sleep(self.pause);
        }
    }

    /// Moves the pointer.
    pub fn move_to(&mut self, to: Point) -> Result<(), SynthError> {
        let to = bounded(to)?;
        self.backend
            .pointer_move(to, self.buttons.last().copied())?;
        self.pointer = to;
        Ok(())
    }

    /// Presses a button at the current pointer position and remembers it as held.
    pub fn button_down(&mut self, button: MouseButton, count: u8) -> Result<(), SynthError> {
        let count = count.clamp(1, MAX_CLICKS);
        self.backend.button(button, true, self.pointer, count)?;
        if !self.buttons.contains(&button) {
            self.buttons.push(button);
        }
        Ok(())
    }

    /// Releases a button at the current pointer position.
    pub fn button_up(&mut self, button: MouseButton, count: u8) -> Result<(), SynthError> {
        self.buttons.retain(|b| *b != button);
        let count = count.clamp(1, MAX_CLICKS);
        self.backend.button(button, false, self.pointer, count)
    }

    /// Moves to `at` and clicks `count` times (2 is a double click, 3 a triple click).
    pub fn click(&mut self, at: Point, button: MouseButton, count: u8) -> Result<(), SynthError> {
        self.move_to(at)?;
        for n in 1..=count.clamp(1, MAX_CLICKS) {
            self.button_down(button, n)?;
            self.wait();
            self.button_up(button, n)?;
            self.wait();
        }
        Ok(())
    }

    /// Presses `button` at `from`, moves to `to` in `steps` equal steps and releases. The
    /// button is released even when a move fails.
    pub fn drag(
        &mut self,
        from: Point,
        to: Point,
        button: MouseButton,
        steps: u32,
    ) -> Result<(), SynthError> {
        let (from, to) = (bounded(from)?, bounded(to)?);
        self.move_to(from)?;
        self.button_down(button, 1)?;
        let moved = self.drag_moves(from, to, steps);
        let released = self.button_up(button, 1);
        moved.and(released)
    }

    fn drag_moves(&mut self, from: Point, to: Point, steps: u32) -> Result<(), SynthError> {
        let steps = steps.clamp(1, MAX_DRAG_STEPS);
        for i in 1..=steps {
            self.wait();
            let t = i as f32 / steps as f32;
            self.move_to(Point::new(
                from.x + (to.x - from.x) * t,
                from.y + (to.y - from.y) * t,
            ))?;
        }
        self.wait();
        Ok(())
    }

    /// Scrolls by lines at the current pointer position.
    pub fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), SynthError> {
        let lines = |n: i32| n.clamp(-MAX_SCROLL_LINES, MAX_SCROLL_LINES);
        self.backend.scroll(lines(dx), lines(dy))
    }

    /// Presses the modifiers, taps the key and releases everything, in reverse order. Keys
    /// are released even when a press fails.
    pub fn press(&mut self, combo: &Combo) -> Result<(), SynthError> {
        let result = self.press_inner(combo);
        let released = self.release_keys();
        result.and(released)
    }

    fn press_inner(&mut self, combo: &Combo) -> Result<(), SynthError> {
        for m in &combo.modifiers {
            // A repeated modifier is already down.
            if self.modifiers.contains(m) {
                continue;
            }
            self.backend.modifier(*m, true)?;
            self.modifiers.push(*m);
            self.wait();
        }
        if let Some(key) = combo.key {
            self.backend.key(key, true)?;
            self.keys.push(key);
            self.wait();
            self.keys.retain(|k| *k != key);
            self.backend.key(key, false)?;
            self.wait();
        }
        Ok(())
    }

    fn release_keys(&mut self) -> Result<(), SynthError> {
        let mut result = Ok(());
        for key in std::mem::take(&mut self.keys).into_iter().rev() {
            result = result.and(self.backend.key(key, false));
        }
        for m in std::mem::take(&mut self.modifiers).into_iter().rev() {
            result = result.and(self.backend.modifier(m, false));
        }
        result
    }

    /// Types `text`: printable characters as text, line breaks as Return, tabs as Tab.
    pub fn type_text(&mut self, text: &str) -> Result<(), SynthError> {
        if text.len() > MAX_TEXT_BYTES {
            return Err(SynthError::Invalid(format!(
                "text is longer than {MAX_TEXT_BYTES} bytes"
            )));
        }
        for part in split_text(text) {
            match part {
                TextPart::Text(run) => self.backend.text(&run)?,
                TextPart::Key(key) => self.press(&Combo {
                    modifiers: Vec::new(),
                    key: Some(KeyCode::Named(key)),
                })?,
            }
            self.wait();
        }
        Ok(())
    }

    /// Releases every held button, key and modifier. Also runs when the value is dropped.
    pub fn release_all(&mut self) -> Result<(), SynthError> {
        let mut result = Ok(());
        for button in std::mem::take(&mut self.buttons).into_iter().rev() {
            result = result.and(self.backend.button(button, false, self.pointer, 1));
        }
        result.and(self.release_keys())
    }
}

impl<B: InputBackend> Drop for Input<B> {
    fn drop(&mut self) {
        let _ = self.release_all();
    }
}
