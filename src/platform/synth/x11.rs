//! X11 input injection with the XTest extension, loaded at run time.

use super::dl::dynamic_api;
use super::{InputBackend, KeyCode, Modifier, NamedKey, SynthError};
use crate::event::MouseButton;
use crate::geometry::Point;
use std::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
use std::ptr;

type Display = *mut c_void;

dynamic_api! {
    struct Xlib in [c"libX11.so.6", c"libX11.so"] {
        XOpenDisplay: fn(*const c_char) -> Display;
        XCloseDisplay: fn(Display) -> c_int;
        XSync: fn(Display, c_int) -> c_int;
        XFlush: fn(Display) -> c_int;
        XKeysymToKeycode: fn(Display, c_ulong) -> u8;
        XDisplayKeycodes: fn(Display, *mut c_int, *mut c_int) -> c_int;
        XGetKeyboardMapping: fn(Display, u8, c_int, *mut c_int) -> *mut c_ulong;
        XChangeKeyboardMapping: fn(Display, c_int, c_int, *const c_ulong, c_int) -> c_int;
        XFree: fn(*mut c_void) -> c_int;
    }
}

dynamic_api! {
    struct Xtst in [c"libXtst.so.6", c"libXtst.so"] {
        XTestQueryExtension: fn(Display, *mut c_int, *mut c_int, *mut c_int, *mut c_int) -> c_int;
        XTestFakeMotionEvent: fn(Display, c_int, c_int, c_int, c_ulong) -> c_int;
        XTestFakeButtonEvent: fn(Display, c_uint, c_int, c_ulong) -> c_int;
        XTestFakeKeyEvent: fn(Display, c_uint, c_int, c_ulong) -> c_int;
    }
}

/// The keysym of `key`'s unshifted form on a US keyboard.
pub(super) fn keysym(key: KeyCode) -> Option<c_ulong> {
    Some(match key {
        KeyCode::Char(c) if c.is_ascii_graphic() => {
            c_ulong::from(u32::from(c.to_ascii_lowercase()))
        }
        KeyCode::Char(_) => return None,
        KeyCode::Named(n) => match n {
            NamedKey::Space => 0x20,
            NamedKey::Backspace => 0xff08,
            NamedKey::Tab => 0xff09,
            NamedKey::Return => 0xff0d,
            NamedKey::Escape => 0xff1b,
            NamedKey::Home => 0xff50,
            NamedKey::Left => 0xff51,
            NamedKey::Up => 0xff52,
            NamedKey::Right => 0xff53,
            NamedKey::Down => 0xff54,
            NamedKey::PageUp => 0xff55,
            NamedKey::PageDown => 0xff56,
            NamedKey::End => 0xff57,
            NamedKey::ForwardDelete => 0xffff,
            NamedKey::F(n @ 1..=12) => 0xffbe + c_ulong::from(n) - 1,
            NamedKey::F(_) => return None,
        },
    })
}

fn modifier_keysym(m: Modifier) -> c_ulong {
    match m {
        Modifier::Shift => 0xffe1,
        Modifier::Ctrl => 0xffe3,
        Modifier::Alt => 0xffe9,
        Modifier::Meta => 0xffeb,
    }
}

/// The keysym that types `c`: Latin-1 characters map to themselves, others to `0x01000000 + code point`.
pub(super) fn char_keysym(c: char) -> c_ulong {
    let cp = u32::from(c);
    if (0x20..0x7f).contains(&cp) || (0xa0..=0xff).contains(&cp) {
        c_ulong::from(cp)
    } else {
        c_ulong::from(0x0100_0000 + cp)
    }
}

/// XTest input on the display named by `DISPLAY`.
pub struct Backend {
    x: Xlib,
    t: Xtst,
    display: Display,
}

// The display connection is only used through `&mut self`.
unsafe impl Send for Backend {}

impl Backend {
    /// Opens the display and checks for the XTest extension.
    pub fn connect() -> Result<Self, SynthError> {
        let unavailable = |m: String| SynthError::Unavailable(m);
        let x = Xlib::load().map_err(unavailable)?;
        let t = Xtst::load().map_err(unavailable)?;
        let display = unsafe { (x.XOpenDisplay)(ptr::null()) };
        if display.is_null() {
            return Err(SynthError::Unavailable(
                "cannot open the X display (is DISPLAY set?)".into(),
            ));
        }
        let (mut a, mut b, mut c, mut d) = (0, 0, 0, 0);
        if unsafe { (t.XTestQueryExtension)(display, &mut a, &mut b, &mut c, &mut d) } == 0 {
            unsafe { (x.XCloseDisplay)(display) };
            return Err(SynthError::Unavailable(
                "the X server has no XTest extension".into(),
            ));
        }
        Ok(Self { x, t, display })
    }

    fn keycode(&self, sym: c_ulong) -> Result<c_uint, SynthError> {
        match unsafe { (self.x.XKeysymToKeycode)(self.display, sym) } {
            0 => Err(SynthError::Invalid(format!(
                "no key produces keysym {sym:#x}"
            ))),
            code => Ok(c_uint::from(code)),
        }
    }

    fn fake_key(&self, code: c_uint, down: bool) {
        unsafe {
            (self.t.XTestFakeKeyEvent)(self.display, code, c_int::from(down), 0);
            (self.x.XFlush)(self.display);
        }
    }

    fn fake_button(&self, button: c_uint, down: bool) {
        unsafe {
            (self.t.XTestFakeButtonEvent)(self.display, button, c_int::from(down), 0);
            (self.x.XFlush)(self.display);
        }
    }

    /// A keycode with no keysyms, usable to type characters the layout lacks.
    fn spare_keycode(&self) -> Result<(c_int, c_int), SynthError> {
        let (mut min, mut max) = (0, 0);
        unsafe { (self.x.XDisplayKeycodes)(self.display, &mut min, &mut max) };
        let count = max - min + 1;
        let mut per = 0;
        let map = unsafe { (self.x.XGetKeyboardMapping)(self.display, min as u8, count, &mut per) };
        if map.is_null() || per <= 0 {
            return Err(SynthError::Failed(
                "cannot read the keyboard mapping".into(),
            ));
        }
        let mut found = None;
        for i in (0..count).rev() {
            let row = (0..per).all(|j| unsafe { *map.add((i * per + j) as usize) } == 0);
            if row {
                found = Some((min + i, per));
                break;
            }
        }
        unsafe { (self.x.XFree)(map.cast()) };
        found.ok_or_else(|| SynthError::Failed("no spare keycode to type with".into()))
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        unsafe { (self.x.XCloseDisplay)(self.display) };
    }
}

fn x_button(b: MouseButton) -> c_uint {
    match b {
        MouseButton::Left => 1,
        MouseButton::Middle => 2,
        MouseButton::Right => 3,
    }
}

impl Backend {
    /// Types each character through the spare `code`, which has `per` keysyms per keycode.
    fn type_chars(&self, text: &str, code: c_int, per: c_int) -> Result<(), SynthError> {
        for c in text.chars() {
            let row = vec![char_keysym(c); per as usize];
            unsafe {
                (self.x.XChangeKeyboardMapping)(self.display, code, per, row.as_ptr(), 1);
                // The server must tell clients about the new mapping before the key arrives.
                (self.x.XSync)(self.display, 0);
            }
            self.fake_key(code as c_uint, true);
            self.fake_key(code as c_uint, false);
            unsafe { (self.x.XSync)(self.display, 0) };
        }
        Ok(())
    }
}

impl InputBackend for Backend {
    fn pointer_move(&mut self, to: Point, _held: Option<MouseButton>) -> Result<(), SynthError> {
        unsafe {
            // Screen -1 means the screen the pointer is on.
            (self.t.XTestFakeMotionEvent)(
                self.display,
                -1,
                to.x.round() as c_int,
                to.y.round() as c_int,
                0,
            );
            (self.x.XFlush)(self.display);
        }
        Ok(())
    }

    fn button(
        &mut self,
        b: MouseButton,
        down: bool,
        _at: Point,
        _count: u8,
    ) -> Result<(), SynthError> {
        self.fake_button(x_button(b), down);
        Ok(())
    }

    fn scroll(&mut self, dx: i32, dy: i32) -> Result<(), SynthError> {
        // Buttons 4/5 scroll up/down, 6/7 left/right.
        for (amount, negative, positive) in [(dy, 4, 5), (dx, 6, 7)] {
            let button = if amount < 0 { negative } else { positive };
            for _ in 0..amount.unsigned_abs() {
                self.fake_button(button, true);
                self.fake_button(button, false);
            }
        }
        Ok(())
    }

    fn modifier(&mut self, m: Modifier, down: bool) -> Result<(), SynthError> {
        let code = self.keycode(modifier_keysym(m))?;
        self.fake_key(code, down);
        Ok(())
    }

    fn key(&mut self, key: KeyCode, down: bool) -> Result<(), SynthError> {
        let sym =
            keysym(key).ok_or_else(|| SynthError::Invalid(format!("no keysym for {key:?}")))?;
        let code = self.keycode(sym)?;
        self.fake_key(code, down);
        Ok(())
    }

    fn text(&mut self, text: &str) -> Result<(), SynthError> {
        let (code, per) = self.spare_keycode()?;
        let result = self.type_chars(text, code, per);
        let empty = vec![0 as c_ulong; per as usize];
        unsafe {
            (self.x.XChangeKeyboardMapping)(self.display, code, per, empty.as_ptr(), 1);
            (self.x.XSync)(self.display, 0);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keysyms_follow_the_x11_tables() {
        assert_eq!(keysym(KeyCode::Char('A')), Some(0x61));
        assert_eq!(keysym(KeyCode::Named(NamedKey::Return)), Some(0xff0d));
        assert_eq!(keysym(KeyCode::Named(NamedKey::F(1))), Some(0xffbe));
        assert_eq!(keysym(KeyCode::Named(NamedKey::F(12))), Some(0xffc9));
        assert_eq!(keysym(KeyCode::Named(NamedKey::F(13))), None);
        assert_eq!(char_keysym('a'), 0x61);
        assert_eq!(char_keysym('é'), 0xe9);
        assert_eq!(char_keysym('✓'), 0x0100_2713);
        assert_eq!(char_keysym('😀'), 0x0101_f600);
    }
}
