//! Input methods on Windows: Chinese, Japanese, Korean and every other script that is composed
//! before it is written, and the caret other parts of the system look for.
//!
//! The text being composed is drawn by the widget, so the system's own window for it stays away.
//! The list of candidates is the system's and stands at the caret. The same caret, which nobody
//! sees twice because it is never shown, tells the emoji panel, dictation and the magnifier where
//! the person writes.

use crate::Event;
use crate::Rect as Area;
use crate::input::Composition;
use std::ffi::c_void;
use std::ops::Range;
use std::ptr::null_mut;

type Handle = *mut c_void;

const WM_IME_STARTCOMPOSITION: u32 = 0x10d;
const WM_IME_ENDCOMPOSITION: u32 = 0x10e;
const WM_IME_COMPOSITION: u32 = 0x10f;
/// `WM_IME_SETCONTEXT`, whose second word says which windows the system shows itself.
pub(super) const WM_IME_SETCONTEXT: u32 = 0x281;
/// `ISC_SHOWUICOMPOSITIONWINDOW`.
pub(super) const OWN_WINDOW: isize = 0x8000_0000;
/// The key an input method took.
pub(super) const VK_PROCESSKEY: u32 = 0xe5;

const GCS_COMPSTR: u32 = 0x8;
const GCS_COMPATTR: u32 = 0x10;
const GCS_CURSORPOS: u32 = 0x80;
const GCS_RESULTSTR: u32 = 0x800;

#[repr(C)]
#[derive(Clone, Copy)]
struct Place {
    x: i32,
    y: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

/// `COMPOSITIONFORM`.
#[repr(C)]
struct CompositionForm {
    style: u32,
    at: Place,
    area: Rect,
}

/// `CANDIDATEFORM`.
#[repr(C)]
struct CandidateForm {
    index: u32,
    style: u32,
    at: Place,
    area: Rect,
}

#[link(name = "imm32")]
unsafe extern "system" {
    fn ImmGetContext(hwnd: Handle) -> Handle;
    fn ImmReleaseContext(hwnd: Handle, context: Handle) -> i32;
    fn ImmGetCompositionStringW(context: Handle, what: u32, to: *mut c_void, room: u32) -> i32;
    fn ImmSetCompositionWindow(context: Handle, form: *const CompositionForm) -> i32;
    fn ImmSetCandidateWindow(context: Handle, form: *const CandidateForm) -> i32;
    fn ImmNotifyIME(context: Handle, action: u32, index: u32, value: u32) -> i32;
    fn ImmAssociateContextEx(hwnd: Handle, context: Handle, flags: u32) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateCaret(hwnd: Handle, picture: Handle, width: i32, height: i32) -> i32;
    fn SetCaretPos(x: i32, y: i32) -> i32;
    fn DestroyCaret() -> i32;
}

/// The input method's side of one window. Lent out while it is in use.
struct Context(Handle, Handle);

impl Context {
    fn of(hwnd: Handle) -> Option<Self> {
        // SAFETY: a plain call, null when the window has none.
        let context = unsafe { ImmGetContext(hwnd) };
        if context.is_null() {
            return None;
        }
        Some(Self(hwnd, context))
    }

    fn bytes(&self, what: u32) -> Option<Vec<u8>> {
        // SAFETY: the first call only counts. The second writes at most what was counted.
        unsafe {
            let size =
                usize::try_from(ImmGetCompositionStringW(self.1, what, null_mut(), 0)).ok()?;
            if size == 0 {
                return Some(Vec::new());
            }
            let mut bytes = Vec::<u8>::new();
            bytes.try_reserve_exact(size).ok()?;
            bytes.resize(size, 0);
            let read =
                ImmGetCompositionStringW(self.1, what, bytes.as_mut_ptr().cast(), size as u32);
            let read = usize::try_from(read).ok()?;
            (read == size).then_some(bytes)
        }
    }

    fn text(&self, what: u32) -> Option<String> {
        let bytes = self.bytes(what)?;
        if bytes.len() % 2 != 0 {
            return None;
        }
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|b| u16::from_ne_bytes([b[0], b[1]]))
            .collect();
        String::from_utf16(&units).ok()
    }

    /// The caret in the composed text, in UTF-16 units.
    fn cursor(&self) -> Option<usize> {
        // SAFETY: this question is answered with the number itself.
        let at = unsafe { ImmGetCompositionStringW(self.1, GCS_CURSORPOS, null_mut(), 0) };
        usize::try_from(at).ok()
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: gives back what `of` borrowed.
        unsafe { ImmReleaseContext(self.0, self.1) };
    }
}

/// The part that the person is choosing characters for, which a converting input method marks with
/// 1 or 3, or else the caret.
fn chosen(marks: &[u8], cursor: Option<usize>) -> Option<Range<usize>> {
    let is_chosen = |mark: &u8| matches!(mark, 1 | 3);
    match marks.iter().position(is_chosen) {
        Some(from) => Some(from..from + marks[from..].iter().take_while(|m| is_chosen(m)).count()),
        None => cursor.map(|at| at..at),
    }
}

/// The typing of one window.
#[derive(Default)]
pub(super) struct Typing {
    composition: Composition,
    /// Whether input methods work here, once that was decided.
    allowed: Option<bool>,
    /// The caret in pixels of the window: x, y, width and height.
    caret: Option<[i32; 4]>,
}

impl Typing {
    /// What a message of the input method means for the content. `None` for every other message.
    pub(super) fn message(&mut self, hwnd: Handle, id: u32, flags: isize) -> Option<Vec<Event>> {
        match id {
            WM_IME_STARTCOMPOSITION => {
                self.place(hwnd);
                Some(Vec::new())
            }
            WM_IME_ENDCOMPOSITION => Some(self.composition.cancel()),
            WM_IME_COMPOSITION => {
                let context = Context::of(hwnd)?;
                Some(self.update(
                    flags as u32,
                    |what| context.text(what),
                    || {
                        let marks = context.bytes(GCS_COMPATTR).unwrap_or_default();
                        chosen(&marks, context.cursor())
                    },
                ))
            }
            _ => None,
        }
    }

    fn update(
        &mut self,
        flags: u32,
        text: impl Fn(u32) -> Option<String>,
        selection: impl FnOnce() -> Option<Range<usize>>,
    ) -> Vec<Event> {
        if flags == 0 {
            return self.composition.cancel();
        }
        let mut events = Vec::new();
        if flags & GCS_RESULTSTR != 0 {
            if let Some(result) = text(GCS_RESULTSTR).filter(|s| !s.is_empty()) {
                events.extend(self.composition.insert(result, None));
            }
        }
        // Windows flags only the parts that changed. A caret move can
        // leave the preedit string untouched.
        let preedit = if flags & GCS_COMPSTR != 0 {
            text(GCS_COMPSTR)
        } else if flags & (GCS_COMPATTR | GCS_CURSORPOS) != 0 {
            self.composition.marked().map(str::to_owned)
        } else {
            None
        };
        if let Some(preedit) = preedit {
            events.extend(self.composition.mark(preedit, selection(), None));
        }
        events
    }

    /// Keeps what is being composed as text, before a click or another window takes the focus.
    pub(super) fn settle(&mut self, hwnd: Handle) -> Vec<Event> {
        let events = self.composition.unmark();
        if !events.is_empty() {
            if let Some(context) = Context::of(hwnd) {
                // NI_COMPOSITIONSTR and CPS_CANCEL: the text is already ours.
                // SAFETY: a plain call on a live context.
                unsafe { ImmNotifyIME(context.1, 0x15, 4, 0) };
            }
        }
        events
    }

    /// Follows the text field: `caret` is its caret in pixels of the window and whether it holds a
    /// secret, or `None` when nothing there takes text. Keys then reach shortcuts as they are, and
    /// no input method sees a secret.
    pub(super) fn follow(&mut self, hwnd: Handle, caret: Option<(Area, bool)>) {
        let allowed = matches!(caret, Some((_, false)));
        if self.allowed != Some(allowed) {
            self.allowed = Some(allowed);
            // IACE_DEFAULT gives the window its usual context back.
            // SAFETY: a plain call on our window.
            unsafe { ImmAssociateContextEx(hwnd, null_mut(), if allowed { 0x10 } else { 0 }) };
        }
        let caret = caret.map(|(r, _)| {
            [
                r.x.round() as i32,
                r.y.round() as i32,
                (r.width.round() as i32).max(1),
                (r.height.round() as i32).max(1),
            ]
        });
        if caret == self.caret {
            return;
        }
        let size = |c: Option<[i32; 4]>| c.map(|c| [c[2], c[3]]);
        // SAFETY: plain calls. The thread has one caret, which belongs to the focused window.
        unsafe {
            match caret {
                Some([x, y, width, height]) => {
                    if size(caret) != size(self.caret) {
                        CreateCaret(hwnd, null_mut(), width, height);
                    }
                    SetCaretPos(x, y);
                }
                None => {
                    DestroyCaret();
                }
            }
        }
        self.caret = caret;
        if allowed {
            self.place(hwnd);
        }
    }

    /// The window lost the focus, and with it the thread's caret.
    pub(super) fn leave(&mut self) {
        if self.caret.take().is_some() {
            // SAFETY: a plain call.
            unsafe { DestroyCaret() };
        }
    }

    /// Puts the list of candidates beside the caret.
    fn place(&self, hwnd: Handle) {
        let (Some([x, y, width, height]), Some(context)) = (self.caret, Context::of(hwnd)) else {
            return;
        };
        let area = Rect {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        };
        let composition = CompositionForm {
            style: 2, // CFS_POINT
            at: Place { x, y },
            area,
        };
        let candidates = CandidateForm {
            index: 0,
            style: 0x80, // CFS_EXCLUDE: beside the area, never over it
            at: Place { x, y: y + height },
            area,
        };
        // SAFETY: the context is live and both forms are on the stack.
        unsafe {
            ImmSetCompositionWindow(context.1, &composition);
            ImmSetCandidateWindow(context.1, &candidates);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ime_can_move_the_caret_and_conversion_without_retyping() {
        let mut typing = Typing::default();
        typing.update(GCS_COMPSTR, |_| Some("東京".into()), || Some(2..2));
        for (flags, marked, expected) in [(GCS_CURSORPOS, 1..1, 3..3), (GCS_COMPATTR, 0..1, 0..3)] {
            let events = typing.update(flags, |_| None, || Some(marked));
            assert!(matches!(
                events.as_slice(),
                [Event::Ime(crate::ImeEvent::Preedit { text, selection: Some(range), .. })]
                    if text == "東京" && *range == expected
            ));
        }
        // A failed query is not an empty composition.
        typing.update(GCS_COMPSTR, |_| None, || Some(0..0));
        assert_eq!(typing.composition.marked(), Some("東京"));
    }

    #[test]
    fn the_part_being_converted_is_marked_and_else_the_caret() {
        assert_eq!(chosen(&[0, 0, 0], Some(2)), Some(2..2));
        assert_eq!(chosen(&[2, 1, 1, 2], Some(4)), Some(1..3));
        assert_eq!(chosen(&[], None), None);
    }
}
