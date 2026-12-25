//! Windows input injection with `SendInput`.

// SAFETY, for each `unsafe` block here without a reason of its own: a Win32 function is called with
// the signature of its header; handles are live or null, which it refuses with an error; out
// pointers and structures are live variables with their size set, and buffers are passed with their
// own length.

use super::{InputBackend, KeyCode, Modifier, NamedKey, SynthError};
use crate::event::MouseButton;
use crate::geometry::Point;
use crate::platform::windows_scale;

#[repr(C)]
#[derive(Clone, Copy)]
struct MouseInput {
    dx: i32,
    dy: i32,
    data: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeybdInput {
    vk: u16,
    scan: u16,
    flags: u32,
    time: u32,
    extra: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
union InputUnion {
    mouse: MouseInput,
    keyboard: KeybdInput,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawInput {
    kind: u32,
    union: InputUnion,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn SendInput(count: u32, inputs: *const RawInput, size: i32) -> u32;
    fn GetSystemMetrics(index: i32) -> i32;
}

const INPUT_MOUSE: u32 = 0;
const INPUT_KEYBOARD: u32 = 1;
const MOUSEEVENTF_MOVE: u32 = 0x0001;
const MOUSEEVENTF_ABSOLUTE: u32 = 0x8000;
const MOUSEEVENTF_VIRTUALDESK: u32 = 0x4000;
const MOUSEEVENTF_WHEEL: u32 = 0x0800;
const MOUSEEVENTF_HWHEEL: u32 = 0x1000;
const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
const KEYEVENTF_KEYUP: u32 = 0x0002;
const KEYEVENTF_UNICODE: u32 = 0x0004;
const WHEEL_DELTA: i32 = 120;

/// The virtual-key code of `key` on a US layout.
fn virtual_key(key: KeyCode) -> Option<u16> {
    Some(match key {
        KeyCode::Char(c) => match c.to_ascii_lowercase() {
            c @ 'a'..='z' => c as u16 - 'a' as u16 + 0x41,
            c @ '0'..='9' => c as u16,
            ';' => 0xba,
            '=' => 0xbb,
            ',' => 0xbc,
            '-' => 0xbd,
            '.' => 0xbe,
            '/' => 0xbf,
            '`' => 0xc0,
            '[' => 0xdb,
            '\\' => 0xdc,
            ']' => 0xdd,
            '\'' => 0xde,
            _ => return None,
        },
        KeyCode::Named(n) => match n {
            NamedKey::Backspace => 0x08,
            NamedKey::Tab => 0x09,
            NamedKey::Return => 0x0d,
            NamedKey::Escape => 0x1b,
            NamedKey::Space => 0x20,
            NamedKey::PageUp => 0x21,
            NamedKey::PageDown => 0x22,
            NamedKey::End => 0x23,
            NamedKey::Home => 0x24,
            NamedKey::Left => 0x25,
            NamedKey::Up => 0x26,
            NamedKey::Right => 0x27,
            NamedKey::Down => 0x28,
            NamedKey::ForwardDelete => 0x2e,
            NamedKey::F(n @ 1..=12) => 0x6f + u16::from(n),
            NamedKey::F(_) => return None,
        },
    })
}

/// Keys whose scan codes carry the extended prefix.
fn is_extended(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::Named(
            NamedKey::PageUp
                | NamedKey::PageDown
                | NamedKey::End
                | NamedKey::Home
                | NamedKey::Left
                | NamedKey::Up
                | NamedKey::Right
                | NamedKey::Down
                | NamedKey::ForwardDelete
        )
    )
}

fn modifier_vk(m: Modifier) -> u16 {
    match m {
        Modifier::Shift => 0x10,
        Modifier::Ctrl => 0x11,
        Modifier::Alt => 0x12,
        Modifier::Meta => 0x5b,
    }
}

/// `SendInput` injection into the interactive desktop. Coordinates are physical pixels of
/// the virtual desktop (make the process per-monitor DPI aware to match capture).
pub struct Backend;

impl Backend {
    /// Windows needs no grant for `SendInput`; windows of higher integrity (elevated) ignore it.
    pub fn connect() -> Result<Self, SynthError> {
        Ok(Self)
    }
}

fn send(inputs: &[RawInput]) -> Result<(), SynthError> {
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<RawInput>() as i32,
        )
    };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(SynthError::Failed(
            "SendInput was blocked (the target window may run elevated)".into(),
        ))
    }
}

fn mouse(dx: i32, dy: i32, data: i32, flags: u32) -> RawInput {
    RawInput {
        kind: INPUT_MOUSE,
        union: InputUnion {
            mouse: MouseInput {
                dx,
                dy,
                data: data as u32,
                flags,
                time: 0,
                extra: 0,
            },
        },
    }
}

fn keyboard(vk: u16, scan: u16, flags: u32) -> RawInput {
    RawInput {
        kind: INPUT_KEYBOARD,
        union: InputUnion {
            keyboard: KeybdInput {
                vk,
                scan,
                flags,
                time: 0,
                extra: 0,
            },
        },
    }
}

/// Maps a pixel on the virtual desktop to the 0..=65535 absolute range.
fn absolute(pos: i32, origin: i32, extent: i32) -> i32 {
    let extent = i64::from(extent.max(2));
    (((i64::from(pos) - i64::from(origin)) * 65535 + (extent - 1) / 2) / (extent - 1))
        .clamp(0, 65535) as i32
}

fn button_flags(b: MouseButton, down: bool) -> u32 {
    match (b, down) {
        (MouseButton::Left, true) => 0x0002,
        (MouseButton::Left, false) => 0x0004,
        (MouseButton::Right, true) => 0x0008,
        (MouseButton::Right, false) => 0x0010,
        (MouseButton::Middle, true) => 0x0020,
        (MouseButton::Middle, false) => 0x0040,
    }
}

impl InputBackend for Backend {
    fn pointer_move(&mut self, to: Point, _held: Option<MouseButton>) -> Result<(), SynthError> {
        // The size of the screens counts in pixels only after this.
        windows_scale::scale();
        let (x, y, w, h) = unsafe {
            (
                GetSystemMetrics(76),
                GetSystemMetrics(77),
                GetSystemMetrics(78),
                GetSystemMetrics(79),
            )
        };
        send(&[mouse(
            absolute(windows_scale::pixels(to.x), x, w),
            absolute(windows_scale::pixels(to.y), y, h),
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        )])
    }

    fn button(
        &mut self,
        b: MouseButton,
        down: bool,
        _at: Point,
        _count: u8,
    ) -> Result<(), SynthError> {
        send(&[mouse(0, 0, 0, button_flags(b, down))])
    }

    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), SynthError> {
        let mut inputs = Vec::new();
        if dy != 0 {
            inputs.push(mouse(0, 0, -dy * WHEEL_DELTA, MOUSEEVENTF_WHEEL));
        }
        if dx != 0 {
            inputs.push(mouse(0, 0, dx * WHEEL_DELTA, MOUSEEVENTF_HWHEEL));
        }
        if inputs.is_empty() {
            return Ok(());
        }
        send(&inputs)
    }

    fn modifier(&mut self, m: Modifier, down: bool) -> Result<(), SynthError> {
        let flags = if down { 0 } else { KEYEVENTF_KEYUP };
        send(&[keyboard(modifier_vk(m), 0, flags)])
    }

    fn key(&mut self, key: KeyCode, down: bool) -> Result<(), SynthError> {
        let vk = virtual_key(key)
            .ok_or_else(|| SynthError::Invalid(format!("no virtual key for {key:?}")))?;
        let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
        if is_extended(key) {
            flags |= KEYEVENTF_EXTENDEDKEY;
        }
        send(&[keyboard(vk, 0, flags)])
    }

    fn text(&mut self, text: &str) -> Result<(), SynthError> {
        let mut inputs = Vec::new();
        for unit in text.encode_utf16() {
            inputs.push(keyboard(0, unit, KEYEVENTF_UNICODE));
            inputs.push(keyboard(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
        }
        send(&inputs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn virtual_keys_and_absolute_mapping() {
        assert_eq!(virtual_key(KeyCode::Char('a')), Some(0x41));
        assert_eq!(virtual_key(KeyCode::Char('Z')), Some(0x5a));
        assert_eq!(virtual_key(KeyCode::Char('0')), Some(0x30));
        assert_eq!(virtual_key(KeyCode::Named(NamedKey::F(1))), Some(0x70));
        assert_eq!(virtual_key(KeyCode::Named(NamedKey::F(12))), Some(0x7b));
        assert_eq!(absolute(0, 0, 1920), 0);
        assert_eq!(absolute(1919, 0, 1920), 65535);
        assert_eq!(absolute(-1920, -1920, 3840), 0);
    }
}
