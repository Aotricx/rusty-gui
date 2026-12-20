//! Chooses between X11 (XTest) and uinput on Linux and other X11 unixes.

use super::{InputBackend, KeyCode, Modifier, SynthError, x11};
use crate::event::MouseButton;
use crate::geometry::Point;

/// The input backend of this session: uinput under Wayland when `/dev/uinput` is writable,
/// otherwise XTest.
pub enum Backend {
    /// XTest on the X display.
    X11(x11::Backend),
    /// A virtual device through `/dev/uinput`.
    #[cfg(target_os = "linux")]
    Uinput(super::uinput::Backend),
}

impl Backend {
    /// Connects to the session's input injection, reporting both reasons when neither works.
    pub fn connect() -> Result<Self, SynthError> {
        #[cfg(target_os = "linux")]
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        #[cfg(target_os = "linux")]
        let uinput = |why: &mut Vec<String>| match super::uinput::Backend::connect() {
            Ok(b) => Some(Self::Uinput(b)),
            Err(e) => {
                why.push(e.to_string());
                None
            }
        };
        let mut why = Vec::new();
        #[cfg(target_os = "linux")]
        if wayland {
            if let Some(b) = uinput(&mut why) {
                return Ok(b);
            }
        }
        match x11::Backend::connect() {
            Ok(b) => return Ok(Self::X11(b)),
            Err(e) => why.push(e.to_string()),
        }
        #[cfg(target_os = "linux")]
        if !wayland {
            if let Some(b) = uinput(&mut why) {
                return Ok(b);
            }
        }
        let message = why.join("; ");
        if message.contains("permission denied") {
            Err(SynthError::PermissionDenied(message))
        } else {
            Err(SynthError::Unavailable(message))
        }
    }

    fn inner(&mut self) -> &mut dyn InputBackend {
        match self {
            Self::X11(b) => b,
            #[cfg(target_os = "linux")]
            Self::Uinput(b) => b,
        }
    }
}

impl InputBackend for Backend {
    fn pointer_move(&mut self, to: Point, held: Option<MouseButton>) -> Result<(), SynthError> {
        self.inner().pointer_move(to, held)
    }
    fn button(
        &mut self,
        b: MouseButton,
        down: bool,
        at: Point,
        count: u8,
    ) -> Result<(), SynthError> {
        self.inner().button(b, down, at, count)
    }
    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), SynthError> {
        self.inner().scroll(dx, dy)
    }
    fn modifier(&mut self, m: Modifier, down: bool) -> Result<(), SynthError> {
        self.inner().modifier(m, down)
    }
    fn key(&mut self, key: KeyCode, down: bool) -> Result<(), SynthError> {
        self.inner().key(key, down)
    }
    fn text(&mut self, text: &str) -> Result<(), SynthError> {
        self.inner().text(text)
    }
}
