//! Input injection through a `/dev/uinput` virtual keyboard and pointer, for Wayland
//! sessions where XTest cannot reach native clients.

use super::{InputBackend, KeyCode, Modifier, NamedKey, SynthError};
use crate::event::MouseButton;
use crate::geometry::Point;
use std::ffi::{c_int, c_ulong};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::path::Path;

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
}

const UI_SET_EVBIT: c_ulong = 0x4004_5564;
const UI_SET_KEYBIT: c_ulong = 0x4004_5565;
const UI_SET_RELBIT: c_ulong = 0x4004_5566;
const UI_SET_ABSBIT: c_ulong = 0x4004_5567;
const UI_DEV_CREATE: c_ulong = 0x5501;
const UI_DEV_DESTROY: c_ulong = 0x5502;

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_REL: u16 = 2;
const EV_ABS: u16 = 3;
const REL_HWHEEL: u16 = 6;
const REL_WHEEL: u16 = 8;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const KEY_MAX_USED: u16 = 0x120;

/// The Linux input-event key code for `key` on a US layout.
pub(super) fn key_code(key: KeyCode) -> Option<u16> {
    Some(match key {
        KeyCode::Char(c) => match c.to_ascii_lowercase() {
            '1'..='9' => 2 + (c as u16 - '1' as u16),
            '0' => 11,
            '-' => 12,
            '=' => 13,
            'q' => 16,
            'w' => 17,
            'e' => 18,
            'r' => 19,
            't' => 20,
            'y' => 21,
            'u' => 22,
            'i' => 23,
            'o' => 24,
            'p' => 25,
            '[' => 26,
            ']' => 27,
            'a' => 30,
            's' => 31,
            'd' => 32,
            'f' => 33,
            'g' => 34,
            'h' => 35,
            'j' => 36,
            'k' => 37,
            'l' => 38,
            ';' => 39,
            '\'' => 40,
            '`' => 41,
            '\\' => 43,
            'z' => 44,
            'x' => 45,
            'c' => 46,
            'v' => 47,
            'b' => 48,
            'n' => 49,
            'm' => 50,
            ',' => 51,
            '.' => 52,
            '/' => 53,
            _ => return None,
        },
        KeyCode::Named(n) => match n {
            NamedKey::Escape => 1,
            NamedKey::Backspace => 14,
            NamedKey::Tab => 15,
            NamedKey::Return => 28,
            NamedKey::Space => 57,
            NamedKey::F(n @ 1..=10) => 58 + u16::from(n),
            NamedKey::F(11) => 87,
            NamedKey::F(12) => 88,
            NamedKey::F(_) => return None,
            NamedKey::Home => 102,
            NamedKey::Up => 103,
            NamedKey::PageUp => 104,
            NamedKey::Left => 105,
            NamedKey::Right => 106,
            NamedKey::End => 107,
            NamedKey::Down => 108,
            NamedKey::PageDown => 109,
            NamedKey::ForwardDelete => 111,
        },
    })
}

fn modifier_code(m: Modifier) -> u16 {
    match m {
        Modifier::Ctrl => 29,
        Modifier::Shift => 42,
        Modifier::Alt => 56,
        Modifier::Meta => 125,
    }
}

/// For a typeable ASCII character: the unshifted key and whether Shift is needed.
pub(super) fn ascii_key(c: char) -> Option<(KeyCode, bool)> {
    const SHIFTED: &str = "!@#$%^&*()_+{}|:\"~<>?";
    const BASE: &str = "1234567890-=[]\\;'`,./";
    // Map each shifted symbol onto its base key; the table mirrors the US layout rows.
    const PAIRS: [(char, char); 21] = [
        ('!', '1'),
        ('@', '2'),
        ('#', '3'),
        ('$', '4'),
        ('%', '5'),
        ('^', '6'),
        ('&', '7'),
        ('*', '8'),
        ('(', '9'),
        (')', '0'),
        ('_', '-'),
        ('+', '='),
        ('{', '['),
        ('}', ']'),
        ('|', '\\'),
        (':', ';'),
        ('"', '\''),
        ('~', '`'),
        ('<', ','),
        ('>', '.'),
        ('?', '/'),
    ];
    debug_assert_eq!(SHIFTED.chars().count(), PAIRS.len());
    debug_assert!(BASE.chars().count() >= PAIRS.len());
    if c == ' ' {
        return Some((KeyCode::Named(NamedKey::Space), false));
    }
    if let Some((_, base)) = PAIRS.iter().find(|(s, _)| *s == c) {
        return Some((KeyCode::Char(*base), true));
    }
    if c.is_ascii_uppercase() {
        return Some((KeyCode::Char(c.to_ascii_lowercase()), true));
    }
    (c.is_ascii_alphanumeric() || BASE.contains(c)).then_some((KeyCode::Char(c), false))
}

/// The size of the desktop in pixels: the preferred mode of the first connected output in
/// `/sys/class/drm`.
pub(super) fn screen_size() -> Option<(i32, i32)> {
    connected_mode(Path::new("/sys/class/drm"))
}

fn connected_mode(drm: &Path) -> Option<(i32, i32)> {
    // The directory also lists cards and render nodes, which have no `status`.
    std::fs::read_dir(drm).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        let status = std::fs::read_to_string(path.join("status")).ok()?;
        if status.trim() != "connected" {
            return None;
        }
        let modes = std::fs::read_to_string(path.join("modes")).ok()?;
        let (w, h) = modes.lines().next()?.split_once('x')?;
        Some((w.parse().ok()?, h.parse().ok()?))
    })
}

#[repr(C)]
struct InputEvent {
    sec: std::ffi::c_long,
    usec: std::ffi::c_long,
    kind: u16,
    code: u16,
    value: i32,
}

/// A virtual input device created through `/dev/uinput`.
pub struct Backend {
    device: File,
    size: (i32, i32),
}

impl Backend {
    /// Creates the virtual device. Fails with [`SynthError::PermissionDenied`] naming
    /// `/dev/uinput` when it cannot be opened for writing.
    pub fn connect() -> Result<Self, SynthError> {
        let device = OpenOptions::new()
            .write(true)
            .open("/dev/uinput")
            .map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => SynthError::Unavailable(
                    "/dev/uinput does not exist (load the uinput kernel module)".into(),
                ),
                _ => SynthError::PermissionDenied(format!(
                    "cannot write /dev/uinput ({e}); add this user to the group that owns it, or add a udev rule"
                )),
            })?;
        let size = screen_size()
            .ok_or_else(|| SynthError::Unavailable("cannot determine the screen size".into()))?;
        let fd = device.as_raw_fd();
        // SAFETY: the device is open, and these requests take a plain number.
        let ioctl_ok = |request: c_ulong, arg: c_int| unsafe { ioctl(fd, request, arg) } >= 0;
        let mut ok = [EV_KEY, EV_REL, EV_ABS, EV_SYN]
            .into_iter()
            .all(|e| ioctl_ok(UI_SET_EVBIT, c_int::from(e)));
        ok &= (1..KEY_MAX_USED).all(|k| ioctl_ok(UI_SET_KEYBIT, c_int::from(k)));
        ok &= [REL_WHEEL, REL_HWHEEL]
            .into_iter()
            .all(|r| ioctl_ok(UI_SET_RELBIT, c_int::from(r)));
        ok &= [0, 1].into_iter().all(|a| ioctl_ok(UI_SET_ABSBIT, a));
        if !ok {
            return Err(SynthError::Failed(
                "uinput refused the device capabilities".into(),
            ));
        }
        // struct uinput_user_dev: name[80], input_id (4 x u16), ff_effects_max, then four
        // arrays of 64 i32 (absmax, absmin, absfuzz, absflat).
        let mut setup = vec![0u8; 80 + 8 + 4 + 4 * 64 * 4];
        let name = b"rusty-gui virtual input";
        setup[..name.len()].copy_from_slice(name);
        setup[80..82].copy_from_slice(&3u16.to_ne_bytes()); // BUS_USB
        setup[82..84].copy_from_slice(&0x1234u16.to_ne_bytes());
        setup[84..86].copy_from_slice(&0x5678u16.to_ne_bytes());
        let absmax = 92;
        setup[absmax..absmax + 4].copy_from_slice(&(size.0 - 1).to_ne_bytes());
        setup[absmax + 4..absmax + 8].copy_from_slice(&(size.1 - 1).to_ne_bytes());
        let mut device = device;
        device
            .write_all(&setup)
            .map_err(|e| SynthError::Failed(format!("cannot configure uinput: {e}")))?;
        // SAFETY: as above, without an argument.
        if unsafe { ioctl(fd, UI_DEV_CREATE) } < 0 {
            return Err(SynthError::Failed(
                "uinput refused to create the device".into(),
            ));
        }
        Ok(Self { device, size })
    }

    fn emit(&mut self, kind: u16, code: u16, value: i32) -> Result<(), SynthError> {
        let event = InputEvent {
            sec: 0,
            usec: 0,
            kind,
            code,
            value,
        };
        // The kernel timestamps events itself; the struct is plain old data.
        // SAFETY: plain integers without padding, read as bytes while `event` lives.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (&raw const event).cast::<u8>(),
                std::mem::size_of::<InputEvent>(),
            )
        };
        self.device
            .write_all(bytes)
            .map_err(|e| SynthError::Failed(format!("uinput write failed: {e}")))
    }

    fn sync(&mut self) -> Result<(), SynthError> {
        self.emit(EV_SYN, 0, 0)
    }

    fn press(&mut self, code: u16, down: bool) -> Result<(), SynthError> {
        self.emit(EV_KEY, code, i32::from(down))?;
        self.sync()
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        // SAFETY: the device is open until it is dropped after this.
        unsafe { ioctl(self.device.as_raw_fd(), UI_DEV_DESTROY) };
    }
}

impl InputBackend for Backend {
    fn pointer_move(&mut self, to: Point, _held: Option<MouseButton>) -> Result<(), SynthError> {
        let x = (to.x.round() as i32).clamp(0, self.size.0 - 1);
        let y = (to.y.round() as i32).clamp(0, self.size.1 - 1);
        self.emit(EV_ABS, 0, x)?;
        self.emit(EV_ABS, 1, y)?;
        self.sync()
    }

    fn button(
        &mut self,
        b: MouseButton,
        down: bool,
        _at: Point,
        _count: u8,
    ) -> Result<(), SynthError> {
        let code = match b {
            MouseButton::Left => BTN_LEFT,
            MouseButton::Right => BTN_RIGHT,
            MouseButton::Middle => BTN_MIDDLE,
        };
        self.press(code, down)
    }

    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), SynthError> {
        if dy != 0 {
            self.emit(EV_REL, REL_WHEEL, -dy)?;
        }
        if dx != 0 {
            self.emit(EV_REL, REL_HWHEEL, dx)?;
        }
        self.sync()
    }

    fn modifier(&mut self, m: Modifier, down: bool) -> Result<(), SynthError> {
        self.press(modifier_code(m), down)
    }

    fn key(&mut self, key: KeyCode, down: bool) -> Result<(), SynthError> {
        let code =
            key_code(key).ok_or_else(|| SynthError::Invalid(format!("no key code for {key:?}")))?;
        self.press(code, down)
    }

    fn text(&mut self, text: &str) -> Result<(), SynthError> {
        for c in text.chars() {
            let (key, shift) = ascii_key(c).ok_or_else(|| {
                SynthError::Invalid(format!(
                    "{c:?} cannot be typed through uinput (only US keyboard characters)"
                ))
            })?;
            let code = key_code(key).ok_or_else(|| SynthError::Invalid(format!("{c:?}")))?;
            if shift {
                self.press(modifier_code(Modifier::Shift), true)?;
            }
            self.press(code, true)?;
            self.press(code, false)?;
            if shift {
                self.press(modifier_code(Modifier::Shift), false)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_without_a_status_or_mode_are_skipped() {
        let root = std::env::temp_dir().join(format!("rusty-gui-drm-{}", std::process::id()));
        for (name, status, modes) in [
            ("card0", None, None),
            ("renderD128", None, None),
            ("card0-HDMI-1", Some("connected\n"), Some("")),
            (
                "card0-DP-1",
                Some("connected\n"),
                Some("2560x1440\n1920x1080\n"),
            ),
        ] {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).expect("dir");
            for (file, text) in [("status", status), ("modes", modes)] {
                if let Some(text) = text {
                    std::fs::write(dir.join(file), text).expect("file");
                }
            }
        }
        let found = connected_mode(&root);
        std::fs::remove_dir_all(&root).ok();
        assert_eq!(found, Some((2560, 1440)));
    }

    #[test]
    fn linux_key_codes_and_ascii_typing() {
        assert_eq!(key_code(KeyCode::Char('1')), Some(2));
        assert_eq!(key_code(KeyCode::Char('9')), Some(10));
        assert_eq!(key_code(KeyCode::Char('q')), Some(16));
        assert_eq!(key_code(KeyCode::Named(NamedKey::F(10))), Some(68));
        assert_eq!(key_code(KeyCode::Named(NamedKey::F(11))), Some(87));
        assert_eq!(ascii_key('A'), Some((KeyCode::Char('a'), true)));
        assert_eq!(ascii_key('?'), Some((KeyCode::Char('/'), true)));
        assert_eq!(ascii_key('7'), Some((KeyCode::Char('7'), false)));
        assert_eq!(
            ascii_key(' '),
            Some((KeyCode::Named(NamedKey::Space), false))
        );
        assert_eq!(ascii_key('é'), None);
        for c in (0x20u8..0x7f).map(char::from) {
            let (k, _) = ascii_key(c).unwrap_or_else(|| panic!("{c:?}"));
            assert!(key_code(k).is_some(), "{c:?}");
        }
    }
}
