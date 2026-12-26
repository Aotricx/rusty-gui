//! NSTextInputClient callbacks. AppKit ranges count UTF-16 code units; events use UTF-8 bytes.

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call. All of it runs on the main thread.

use super::macos::*;
use crate::{
    Event, Modifiers, Rect, UiContext,
    input::{Composition, committed_text, query_document, utf8_to_utf16, utf16_to_utf8},
};
use std::{
    ffi::{CStr, c_char, c_void},
    ops::Range,
    ptr,
};

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct NativeRange {
    location: usize,
    length: usize,
}
impl NativeRange {
    pub(super) const NONE: Self = Self {
        location: isize::MAX as usize,
        length: 0,
    };
    pub(super) fn units(self) -> Option<Range<usize>> {
        if self.location >= Self::NONE.location {
            return None;
        }
        Some(self.location..self.location.checked_add(self.length)?)
    }
}
impl From<Range<usize>> for NativeRange {
    fn from(r: Range<usize>) -> Self {
        Self {
            location: r.start,
            length: r.end.saturating_sub(r.start),
        }
    }
}

unsafe extern "C" {
    fn objc_getProtocol(name: *const c_char) -> Id;
    fn class_addProtocol(class: Id, protocol: Id) -> Bool;
}

pub(super) fn register(view: Id, bool_getter: &CStr) {
    unsafe {
        class_addProtocol(view, objc_getProtocol(c"NSTextInputClient".as_ptr()));
        for (name, imp, encoding) in [
            (
                "insertText:replacementRange:",
                insert as *const c_void,
                c"v@:@{_NSRange=QQ}",
            ),
            (
                "setMarkedText:selectedRange:replacementRange:",
                mark as *const c_void,
                c"v@:@{_NSRange=QQ}{_NSRange=QQ}",
            ),
            ("unmarkText", unmark as *const c_void, c"v@:"),
            ("doCommandBySelector:", command as *const c_void, c"v@::"),
            (
                "selectedRange",
                selected_range as *const c_void,
                c"{_NSRange=QQ}@:",
            ),
            (
                "markedRange",
                marked_range as *const c_void,
                c"{_NSRange=QQ}@:",
            ),
            (
                "hasMarkedText",
                has_marked_text as *const c_void,
                bool_getter,
            ),
            (
                "attributedSubstringForProposedRange:actualRange:",
                substring as *const c_void,
                c"@@:{_NSRange=QQ}^{_NSRange=QQ}",
            ),
            (
                "validAttributesForMarkedText",
                attributes as *const c_void,
                c"@@:",
            ),
            (
                "firstRectForCharacterRange:actualRange:",
                first_rect as *const c_void,
                c"{CGRect={CGPoint=dd}{CGSize=dd}}@:{_NSRange=QQ}^{_NSRange=QQ}",
            ),
            (
                "characterIndexForPoint:",
                character_index as *const c_void,
                c"Q@:{CGPoint=dd}",
            ),
        ] {
            class_addMethod(view, sel(name), imp, encoding.as_ptr());
        }
    }
}

// interpretKeyEvents: is synchronous and can invoke several client methods. Never
// borrow the registry or LiveState across an AppKit call or widget dispatch.
pub(super) fn interpret(view: Id, event: Id) {
    unsafe {
        let array: unsafe extern "C" fn(Id, Sel, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let events = array(cls("NSArray"), sel("arrayWithObject:"), event);
        msg_void_id(view, sel("interpretKeyEvents:"), events);
    }
}

pub(super) fn string(value: Id) -> String {
    unsafe {
        let is_kind: unsafe extern "C" fn(Id, Sel, Id) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        let plain = if is_kind(value, sel("isKindOfClass:"), cls("NSAttributedString")) == YES {
            msg_id(value, sel("string"))
        } else {
            value
        };
        let utf8 = msg_id(plain, sel("UTF8String")).cast::<c_char>();
        if utf8.is_null() {
            return String::new();
        }
        CStr::from_ptr(utf8).to_string_lossy().into_owned()
    }
}

fn context(state: &LiveState) -> UiContext<'_> {
    let w = &state.window;
    UiContext {
        theme: &w.theme,
        focused: w.focused,
        scale_factor: w.scale_factor,
        compact: w.compact,
        focus_visible: state.input.focus_visible,
    }
}

fn document(state: &LiveState) -> Option<(String, Range<usize>)> {
    let widget = state.widget.as_ref()?;
    query_document(|| {
        widget.ime_cursor_rect(&context(state));
    })
}

fn marked(state: &LiveState) -> Option<Range<usize>> {
    let start = state.anchor.as_ref()?.start;
    Some(start..start + state.ime.marked()?.encode_utf16().count())
}

// The virtual marked range is not a range in the committed document.
fn replacement(state: &LiveState, native: NativeRange) -> Option<Range<usize>> {
    let units = native.units()?;
    if Some(&units) == marked(state).as_ref() {
        return None;
    }
    let (text, _) = document(state)?;
    utf16_to_utf8(&text, units)
}

fn update(view: Id, f: impl FnOnce(&mut LiveState) -> Vec<Event>) {
    let Some(live) = live(view) else { return };
    let events = {
        let Ok(mut state) = live.try_borrow_mut() else {
            return;
        };
        let events = f(&mut state);
        if state.ime.marked().is_none() {
            state.anchor = None;
        }
        events
    };
    for event in events {
        dispatch_live_event(view, &event);
    }
}

extern "C" fn insert(view: Id, _: Sel, value: Id, range: NativeRange) {
    let text = string(value);
    let Some(text) = committed_text(Modifiers::default(), &text) else {
        return;
    };
    update(view, |s| {
        let replace = replacement(s, range);
        s.ime.insert(text, replace)
    });
}

extern "C" fn mark(view: Id, _: Sel, value: Id, selection: NativeRange, range: NativeRange) {
    let text = string(value);
    update(view, |s| {
        let replace = replacement(s, range);
        if s.anchor.is_none() || replace.is_some() {
            s.anchor = Some(
                document(s)
                    .and_then(|(doc, current)| {
                        utf8_to_utf16(&doc, replace.clone().unwrap_or(current))
                    })
                    .unwrap_or(0..0),
            );
        }
        s.ime.mark(text, selection.units(), replace)
    });
}

extern "C" fn unmark(view: Id, _: Sel) {
    update(view, |s| s.ime.unmark());
}
/// Accepts the marked text because the person goes elsewhere, with a click or to another window.
/// Call it before the widgets learn of that, so the text stays where it was typed.
pub(super) fn settle(view: Id) {
    end(view, Composition::unmark);
}
pub(super) fn cancel(view: Id) {
    end(view, Composition::cancel);
}
fn end(view: Id, how: impl FnOnce(&mut Composition) -> Vec<Event>) {
    if has_mark(view) {
        update(view, |s| how(&mut s.ime));
        unsafe {
            msg_void(msg_id(view, sel("inputContext")), sel("discardMarkedText"));
        }
    }
}

extern "C" fn command(view: Id, _: Sel, action: Sel) {
    // Non-composing navigation already went through KeyDown.
    if action == sel("cancelOperation:") {
        cancel(view);
    }
}

pub(super) fn has_mark(view: Id) -> bool {
    live(view).is_some_and(|s| s.try_borrow().is_ok_and(|s| s.ime.marked().is_some()))
}
extern "C" fn has_marked_text(view: Id, _: Sel) -> Bool {
    has_mark(view) as Bool
}
extern "C" fn marked_range(view: Id, _: Sel) -> NativeRange {
    live(view)
        .and_then(|s| marked(&*s.try_borrow().ok()?))
        .map_or(NativeRange::NONE, Into::into)
}

extern "C" fn selected_range(view: Id, _: Sel) -> NativeRange {
    live(view)
        .and_then(|live| {
            let s = live.try_borrow().ok()?;
            if let Some(mark) = marked(&s) {
                let sel = s.ime.selection().unwrap_or(mark.len()..mark.len());
                Some(mark.start + sel.start..mark.start + sel.end)
            } else {
                let (text, selection) = document(&s)?;
                utf8_to_utf16(&text, selection)
            }
        })
        .unwrap_or(0..0)
        .into()
}

extern "C" fn substring(view: Id, _: Sel, range: NativeRange, actual: *mut NativeRange) -> Id {
    let value = live(view).and_then(|live| {
        let s = live.try_borrow().ok()?;
        let (mut text, _) = document(&s)?;
        if let (Some(anchor), Some(preedit)) = (&s.anchor, s.ime.marked()) {
            text.replace_range(utf16_to_utf8(&text, anchor.clone())?, preedit);
        }
        Some(text.get(utf16_to_utf8(&text, range.units()?)?)?.to_owned())
    });
    let Some(text) = value else {
        return ptr::null_mut();
    };
    unsafe {
        let init: unsafe extern "C" fn(Id, Sel, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let result = init(
            msg_id(cls("NSAttributedString"), sel("alloc")),
            sel("initWithString:"),
            nsstring(&text.replace('\0', "�")),
        );
        if !actual.is_null() {
            actual.write(range);
        }
        msg_id(result, sel("autorelease"))
    }
}
extern "C" fn attributes(_: Id, _: Sel) -> Id {
    unsafe { msg_id(cls("NSArray"), sel("array")) }
}

pub(super) fn screen_rect(view: Id, rect: Rect) -> NSRect {
    unsafe {
        let bounds = msg_rect(view, sel("bounds"));
        let zoom = super::macos::zoom_of(view);
        let point = NSPoint {
            x: f64::from(rect.x) * zoom,
            y: bounds.size.height - f64::from(rect.bottom()) * zoom,
        };
        let origin = msg_point_from_view(view, sel("convertPoint:toView:"), point, ptr::null_mut());
        let window = msg_id(view, sel("window"));
        let convert: unsafe extern "C" fn(Id, Sel, NSPoint) -> NSPoint =
            std::mem::transmute(objc_msgSend as *const c_void);
        NSRect {
            origin: convert(window, sel("convertPointToScreen:"), origin),
            size: NSSize {
                width: f64::from(rect.width) * zoom,
                height: f64::from(rect.height) * zoom,
            },
        }
    }
}
fn caret(view: Id) -> Option<Rect> {
    let live = live(view)?;
    let s = live.try_borrow().ok()?;
    s.widget.as_ref()?.ime_cursor_rect(&context(&s))
}

extern "C" fn first_rect(view: Id, cmd: Sel, _: NativeRange, actual: *mut NativeRange) -> NSRect {
    if !actual.is_null() {
        unsafe {
            actual.write(selected_range(view, cmd));
        }
    }
    screen_rect(view, caret(view).unwrap_or(Rect::ZERO))
}
extern "C" fn character_index(view: Id, cmd: Sel, point: NSPoint) -> usize {
    let Some(rect) = caret(view) else {
        return NativeRange::NONE.location;
    };
    let r = screen_rect(view, rect);
    if point.y >= r.origin.y && point.y <= r.origin.y + r.size.height {
        selected_range(view, cmd).location
    } else {
        NativeRange::NONE.location
    }
}
