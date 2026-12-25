//! macOS input injection with `CGEvent`.

// SAFETY, for each `unsafe` block here without a reason of its own: a C function of a system
// framework is called with the signature of its header; references are checked for null first and
// released once, when they came from a `Create` or `Copy` function; out pointers and buffers are
// live, with their own length.

use super::{InputBackend, KeyCode, Modifier, NamedKey, SynthError};
use crate::event::MouseButton;
use crate::geometry::Point;
use std::ffi::c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CgPoint {
    x: f64,
    y: f64,
}

type CfRef = *mut c_void;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceCreate(state: i32) -> CfRef;
    fn CGEventCreateMouseEvent(source: CfRef, kind: u32, at: CgPoint, button: u32) -> CfRef;
    fn CGEventCreateKeyboardEvent(source: CfRef, key: u16, down: bool) -> CfRef;
    fn CGEventCreateScrollWheelEvent2(
        source: CfRef,
        units: u32,
        count: u32,
        w1: i32,
        w2: i32,
        w3: i32,
    ) -> CfRef;
    fn CGEventKeyboardSetUnicodeString(event: CfRef, len: usize, text: *const u16);
    fn CGEventSetFlags(event: CfRef, flags: u64);
    fn CGEventSetIntegerValueField(event: CfRef, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: CfRef);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: CfRef);
    fn CFDictionaryCreate(
        allocator: CfRef,
        keys: *const CfRef,
        values: *const CfRef,
        count: isize,
        key_callbacks: CfRef,
        value_callbacks: CfRef,
    ) -> CfRef;
    static kCFBooleanTrue: CfRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
    fn AXIsProcessTrustedWithOptions(options: CfRef) -> bool;
    static kAXTrustedCheckOptionPrompt: CfRef;
}

/// Whether the Accessibility permission, which macOS requires for synthesised input, is
/// granted to this process.
#[must_use]
pub fn accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// Like [`accessibility_trusted`], and when not trusted asks macOS to show its prompt that
/// leads to System Settings. Returns the state before the owner answers.
#[must_use]
pub fn request_accessibility_trust() -> bool {
    unsafe {
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let options = CFDictionaryCreate(
            std::ptr::null_mut(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast_mut().cast(),
            (&raw const kCFTypeDictionaryValueCallBacks)
                .cast_mut()
                .cast(),
        );
        let trusted = AXIsProcessTrustedWithOptions(options);
        if !options.is_null() {
            CFRelease(options);
        }
        trusted
    }
}

const MASK_SHIFT: u64 = 1 << 17;
const MASK_CONTROL: u64 = 1 << 18;
const MASK_ALTERNATE: u64 = 1 << 19;
const MASK_COMMAND: u64 = 1 << 20;

fn modifier_mask(m: Modifier) -> u64 {
    match m {
        Modifier::Shift => MASK_SHIFT,
        Modifier::Ctrl => MASK_CONTROL,
        Modifier::Alt => MASK_ALTERNATE,
        Modifier::Meta => MASK_COMMAND,
    }
}

fn modifier_keycode(m: Modifier) -> u16 {
    match m {
        Modifier::Meta => 55,
        Modifier::Shift => 56,
        Modifier::Alt => 58,
        Modifier::Ctrl => 59,
    }
}

/// The ANSI (US layout) virtual key code for `key`.
fn keycode(key: KeyCode) -> Option<u16> {
    Some(match key {
        KeyCode::Char(c) => match c.to_ascii_lowercase() {
            'a' => 0,
            's' => 1,
            'd' => 2,
            'f' => 3,
            'h' => 4,
            'g' => 5,
            'z' => 6,
            'x' => 7,
            'c' => 8,
            'v' => 9,
            'b' => 11,
            'q' => 12,
            'w' => 13,
            'e' => 14,
            'r' => 15,
            'y' => 16,
            't' => 17,
            '1' => 18,
            '2' => 19,
            '3' => 20,
            '4' => 21,
            '6' => 22,
            '5' => 23,
            '=' => 24,
            '9' => 25,
            '7' => 26,
            '-' => 27,
            '8' => 28,
            '0' => 29,
            ']' => 30,
            'o' => 31,
            'u' => 32,
            '[' => 33,
            'i' => 34,
            'p' => 35,
            'l' => 37,
            'j' => 38,
            '\'' => 39,
            'k' => 40,
            ';' => 41,
            '\\' => 42,
            ',' => 43,
            '/' => 44,
            'n' => 45,
            'm' => 46,
            '.' => 47,
            '`' => 50,
            _ => return None,
        },
        KeyCode::Named(n) => match n {
            NamedKey::Return => 36,
            NamedKey::Tab => 48,
            NamedKey::Space => 49,
            NamedKey::Backspace => 51,
            NamedKey::Escape => 53,
            NamedKey::ForwardDelete => 117,
            NamedKey::Home => 115,
            NamedKey::End => 119,
            NamedKey::PageUp => 116,
            NamedKey::PageDown => 121,
            NamedKey::Left => 123,
            NamedKey::Right => 124,
            NamedKey::Down => 125,
            NamedKey::Up => 126,
            NamedKey::F(n) => *[122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111]
                .get(usize::from(n).checked_sub(1)?)?,
        },
    })
}

/// `CGEvent` input injection. Requires the Accessibility permission.
pub struct Backend {
    source: CfRef,
    flags: u64,
}

impl Backend {
    /// Creates the event source. Fails with [`SynthError::PermissionDenied`] naming
    /// Accessibility when the process is not trusted.
    pub fn connect() -> Result<Self, SynthError> {
        if !accessibility_trusted() {
            return Err(SynthError::PermissionDenied(
                "allow this app in System Settings > Privacy & Security > Accessibility".into(),
            ));
        }
        // kCGEventSourceStatePrivate: the events do not mix with the owner's real key state.
        let source = unsafe { CGEventSourceCreate(-1) };
        if source.is_null() {
            return Err(SynthError::Unavailable(
                "cannot create an event source".into(),
            ));
        }
        Ok(Self { source, flags: 0 })
    }

    fn post(&self, event: CfRef) -> Result<(), SynthError> {
        if event.is_null() {
            return Err(SynthError::Failed("cannot create the event".into()));
        }
        unsafe {
            CGEventSetFlags(event, self.flags);
            CGEventPost(0, event); // kCGHIDEventTap
            CFRelease(event);
        }
        Ok(())
    }

    fn key_event(&self, code: u16, down: bool) -> Result<(), SynthError> {
        self.post(unsafe { CGEventCreateKeyboardEvent(self.source, code, down) })
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        unsafe { CFRelease(self.source) };
    }
}

fn button_number(b: MouseButton) -> u32 {
    match b {
        MouseButton::Left => 0,
        MouseButton::Right => 1,
        MouseButton::Middle => 2,
    }
}

impl InputBackend for Backend {
    fn pointer_move(&mut self, to: Point, held: Option<MouseButton>) -> Result<(), SynthError> {
        let (kind, button) = match held {
            None => (5, 0), // kCGEventMouseMoved
            Some(MouseButton::Left) => (6, 0),
            Some(MouseButton::Right) => (7, 1),
            Some(MouseButton::Middle) => (27, 2),
        };
        let at = CgPoint {
            x: f64::from(to.x),
            y: f64::from(to.y),
        };
        self.post(unsafe { CGEventCreateMouseEvent(self.source, kind, at, button) })
    }

    fn button(
        &mut self,
        b: MouseButton,
        down: bool,
        at: Point,
        count: u8,
    ) -> Result<(), SynthError> {
        let kind = match (b, down) {
            (MouseButton::Left, true) => 1,
            (MouseButton::Left, false) => 2,
            (MouseButton::Right, true) => 3,
            (MouseButton::Right, false) => 4,
            (_, true) => 25,
            (_, false) => 26,
        };
        let at = CgPoint {
            x: f64::from(at.x),
            y: f64::from(at.y),
        };
        let event = unsafe { CGEventCreateMouseEvent(self.source, kind, at, button_number(b)) };
        if !event.is_null() {
            // kCGMouseEventClickState
            unsafe { CGEventSetIntegerValueField(event, 1, i64::from(count)) };
        }
        self.post(event)
    }

    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), SynthError> {
        // Line units; wheel1 is vertical (positive up), wheel2 horizontal (positive left).
        self.post(unsafe { CGEventCreateScrollWheelEvent2(self.source, 1, 2, -dy, -dx, 0) })
    }

    fn modifier(&mut self, m: Modifier, down: bool) -> Result<(), SynthError> {
        if down {
            self.flags |= modifier_mask(m);
        } else {
            self.flags &= !modifier_mask(m);
        }
        self.key_event(modifier_keycode(m), down)
    }

    fn key(&mut self, key: KeyCode, down: bool) -> Result<(), SynthError> {
        let code = keycode(key)
            .ok_or_else(|| SynthError::Invalid(format!("no macOS key code for {key:?}")))?;
        self.key_event(code, down)
    }

    fn text(&mut self, text: &str) -> Result<(), SynthError> {
        let units: Vec<u16> = text.encode_utf16().collect();
        for down in [true, false] {
            let event = unsafe { CGEventCreateKeyboardEvent(self.source, 0, down) };
            if !event.is_null() {
                unsafe { CGEventKeyboardSetUnicodeString(event, units.len(), units.as_ptr()) };
            }
            self.post(event)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_table_covers_letters_digits_and_named_keys() {
        assert_eq!(keycode(KeyCode::Char('a')), Some(0));
        assert_eq!(keycode(KeyCode::Char('A')), Some(0));
        assert_eq!(keycode(KeyCode::Char('6')), Some(22));
        assert_eq!(keycode(KeyCode::Named(NamedKey::Return)), Some(36));
        assert_eq!(keycode(KeyCode::Named(NamedKey::F(1))), Some(122));
        assert_eq!(keycode(KeyCode::Named(NamedKey::F(12))), Some(111));
        assert_eq!(keycode(KeyCode::Named(NamedKey::F(0))), None);
        assert_eq!(keycode(KeyCode::Char('é')), None);
        let mut seen = std::collections::HashSet::new();
        for c in "abcdefghijklmnopqrstuvwxyz0123456789-=[]\\;',./`".chars() {
            assert!(
                keycode(KeyCode::Char(c)).is_some_and(|code| seen.insert(code)),
                "{c}"
            );
        }
    }
}
