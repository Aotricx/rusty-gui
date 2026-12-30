//! Files, pictures and text dragged onto a window from another program (XDND, version 5).

use super::{Client, Conn, Header, Selection, Window, XEvent, Xid};
use crate::event::{DragPhase, DropPayload};
use crate::{Event, Point};
use std::ffi::{c_long, c_ulong};
use std::ptr::null_mut;

/// The most bytes taken from another program.
const MAX_BYTES: usize = 64 << 20;
const VERSION: c_long = 5;

/// The names the protocol uses on one connection.
pub(super) struct Names {
    aware: Xid,
    enter: Xid,
    position: Xid,
    status: Xid,
    leave: Xid,
    drop: Xid,
    finished: Xid,
    selection: Xid,
    list: Xid,
    copy: Xid,
    incr: Xid,
    /// The kinds taken, the best first.
    kinds: [(Xid, Kind); 7],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Files,
    Png,
    Text,
    Latin1,
}

impl Names {
    pub(super) fn new(atom: impl Fn(&std::ffi::CStr) -> Xid) -> Self {
        Self {
            aware: atom(c"XdndAware"),
            enter: atom(c"XdndEnter"),
            position: atom(c"XdndPosition"),
            status: atom(c"XdndStatus"),
            leave: atom(c"XdndLeave"),
            drop: atom(c"XdndDrop"),
            finished: atom(c"XdndFinished"),
            selection: atom(c"XdndSelection"),
            list: atom(c"XdndTypeList"),
            copy: atom(c"XdndActionCopy"),
            incr: atom(c"INCR"),
            kinds: [
                (atom(c"text/uri-list"), Kind::Files),
                (atom(c"image/png"), Kind::Png),
                (atom(c"text/plain;charset=utf-8"), Kind::Text),
                (atom(c"UTF8_STRING"), Kind::Text),
                (atom(c"text/plain;charset=UTF-8"), Kind::Text),
                (atom(c"text/plain"), Kind::Text),
                (atom(c"STRING"), Kind::Latin1),
            ],
        }
    }

    /// What of `offered` is asked for, the best first.
    fn wanted(&self, offered: &[Xid]) -> Vec<(Xid, Kind)> {
        self.kinds
            .iter()
            .filter(|(atom, _)| offered.contains(atom))
            .copied()
            .collect()
    }
}

/// A drag over one window.
#[derive(Default)]
pub(super) struct Drag {
    source: Xid,
    wanted: Vec<(Xid, Kind)>,
    at: Point,
    /// The widget was told that something is over it.
    entered: bool,
    accepted: bool,
    /// The kind asked for after the drop, and the time of the drop.
    asked: Option<(Kind, c_ulong)>,
    /// Bytes of a large value that comes in parts.
    parts: Option<Vec<u8>>,
    /// An address that is no file, used when nothing better was offered.
    spare: Option<String>,
}

fn file_drop(phase: DragPhase, pos: Point, payload: Option<DropPayload>) -> Event {
    Event::FileDrop {
        phase,
        pos,
        payload,
    }
}

impl Window {
    /// Tells other programs that this window takes what is dragged onto it.
    pub(super) fn take_drops(&self) {
        self.set_property(self.c.drop.aware, 4, &[VERSION as c_ulong]);
    }
}

impl Drag {
    /// Handles a message of the protocol. `dispatch` gives an event to the window's content and
    /// says whether it was taken. Returns whether the message belonged here.
    pub(super) fn message(
        &mut self,
        window: &Window,
        message: &Client,
        mut dispatch: impl FnMut(Event) -> bool,
    ) -> bool {
        let (c, names, data) = (&window.c, &window.c.drop, &message.data);
        let kind = message.message_type;
        if message.format != 32
            || ![names.enter, names.position, names.leave, names.drop].contains(&kind)
        {
            return false;
        }
        let source = data[0] as Xid;
        if kind == names.enter {
            self.end(&mut dispatch);
            let offered: Vec<Xid> = if data[1] & 1 == 0 {
                data[2..].iter().map(|atom| *atom as Xid).collect()
            } else {
                c.longs(source, names.list)
            };
            self.source = source;
            self.wanted = names.wanted(&offered);
            return true;
        }
        if source != self.source || self.asked.is_some() {
            return true;
        }
        if kind == names.position {
            let (x, y) = ((data[2] >> 16) as u16, data[2] as u16);
            let origin = window.origin();
            self.at =
                crate::platform::x11_scale::point(f32::from(x) - origin.x, f32::from(y) - origin.y);
            if !self.wanted.is_empty() {
                if !std::mem::replace(&mut self.entered, true) {
                    dispatch(file_drop(DragPhase::Enter, self.at, None));
                }
                self.accepted = dispatch(file_drop(DragPhase::Hover, self.at, None));
            }
            // An empty rectangle: every movement is wanted.
            let copy = if self.accepted { names.copy } else { 0 };
            let taken = c_long::from(self.accepted);
            window.send(
                self.source,
                names.status,
                [window.id as c_long, taken, 0, 0, copy as c_long],
            );
        } else if kind == names.leave {
            self.end(&mut dispatch);
        } else if self.accepted {
            self.ask(window, data[2] as c_ulong);
        } else {
            self.finish(window, None, &mut dispatch);
        }
        true
    }

    /// Asks for the best kind left.
    fn ask(&mut self, window: &Window, time: c_ulong) {
        let (atom, kind) = self.wanted.remove(0);
        self.asked = Some((kind, time));
        let c = &window.c;
        // SAFETY: plain call on a live connection and window.
        unsafe {
            (c.x.XConvertSelection)(
                c.display,
                c.drop.selection,
                atom,
                c.drop.selection,
                window.id,
                time,
            );
        }
    }

    /// The other program answered. Returns whether the answer belonged here.
    pub(super) fn answer(
        &mut self,
        window: &Window,
        answer: &Selection,
        mut dispatch: impl FnMut(Event) -> bool,
    ) -> bool {
        let names = &window.c.drop;
        if answer.selection != names.selection || self.asked.is_none() {
            return false;
        }
        if answer.property == 0 {
            self.received(window, Vec::new(), &mut dispatch);
            return true;
        }
        let (kind, bytes) = window.c.take_property(window.id, names.selection);
        if kind == names.incr {
            self.parts = Some(Vec::new());
        } else {
            self.received(window, bytes, &mut dispatch);
        }
        true
    }

    /// The next part of a large value may have arrived.
    pub(super) fn part(
        &mut self,
        window: &Window,
        atom: Xid,
        mut dispatch: impl FnMut(Event) -> bool,
    ) {
        let Some(parts) = self.parts.as_mut() else {
            return;
        };
        if atom != window.c.drop.selection {
            return;
        }
        let (kind, bytes) = window.c.take_property(window.id, atom);
        if kind == 0 {
            // The property was removed, not written.
            return;
        }
        if !bytes.is_empty() && parts.len() + bytes.len() <= MAX_BYTES {
            parts.extend(bytes);
            return;
        }
        let all = if bytes.is_empty() {
            self.parts.take().unwrap_or_default()
        } else {
            Vec::new()
        };
        self.parts = None;
        self.received(window, all, &mut dispatch);
    }

    fn received(
        &mut self,
        window: &Window,
        bytes: Vec<u8>,
        dispatch: &mut impl FnMut(Event) -> bool,
    ) {
        let Some((kind, time)) = self.asked else {
            return;
        };
        let payload = match read(kind, bytes) {
            Ok(payload) => Some(payload),
            Err(address) => {
                self.spare = self.spare.take().or(address);
                None
            }
        };
        // A picture dragged from a page names its address first. The picture itself is better.
        let better = |kind: &Kind| self.spare.is_none() || *kind == Kind::Png;
        self.wanted.retain(|(_, kind)| better(kind));
        if payload.is_none() && !self.wanted.is_empty() {
            self.ask(window, time);
            return;
        }
        let payload = payload.or_else(|| self.spare.take().map(DropPayload::Text));
        self.finish(window, payload, dispatch);
    }

    fn finish(
        &mut self,
        window: &Window,
        payload: Option<DropPayload>,
        dispatch: &mut impl FnMut(Event) -> bool,
    ) {
        let names = &window.c.drop;
        let taken = payload.is_some();
        if taken {
            dispatch(file_drop(DragPhase::Drop, self.at, payload));
            self.entered = false;
        }
        let copy = if taken { names.copy } else { 0 };
        window.send(
            self.source,
            names.finished,
            [
                window.id as c_long,
                c_long::from(taken),
                copy as c_long,
                0,
                0,
            ],
        );
        self.end(dispatch);
    }

    /// Forgets the drag and tells the content that nothing is over it any more.
    fn end(&mut self, dispatch: &mut impl FnMut(Event) -> bool) {
        if std::mem::take(self).entered {
            dispatch(file_drop(DragPhase::Leave, Point::new(0., 0.), None));
        }
    }
}

/// What the bytes hold. An address that is no file is the error, if there is one.
fn read(kind: Kind, bytes: Vec<u8>) -> Result<DropPayload, Option<String>> {
    if bytes.is_empty() || bytes.len() > MAX_BYTES {
        return Err(None);
    }
    match kind {
        Kind::Files => {
            let (files, others) = crate::platform::uri_list::parse(&bytes);
            if files.is_empty() {
                Err((!others.is_empty()).then(|| others.join("\n")))
            } else {
                Ok(DropPayload::Files(files))
            }
        }
        Kind::Png => bytes
            .starts_with(&crate::clipboard::PNG_SIGNATURE)
            .then_some(DropPayload::Png(bytes))
            .ok_or(None),
        Kind::Text => {
            let text = String::from_utf8_lossy(&bytes);
            let text = text.trim_end_matches('\0');
            (!text.is_empty())
                .then(|| DropPayload::Text(text.to_owned()))
                .ok_or(None)
        }
        Kind::Latin1 => Ok(DropPayload::Text(
            bytes.iter().map(|b| char::from(*b)).collect(),
        )),
    }
}

impl Conn {
    /// The 32-bit values of a property.
    pub(super) fn longs(&self, window: Xid, property: Xid) -> Vec<c_ulong> {
        self.property(window, property, false, |data, format, count| {
            if format != 32 {
                return Vec::new();
            }
            // SAFETY: Xlib hands out 32-bit values as longs, `count` of them.
            unsafe { std::slice::from_raw_parts(data.cast::<c_ulong>(), count) }.to_vec()
        })
        .map(|(_, values)| values)
        .unwrap_or_default()
    }

    /// The text of a property.
    pub(super) fn text(&self, window: Xid, property: Xid) -> String {
        let (_, bytes) = self.bytes(window, property, false);
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// Takes a property away with its bytes and returns its type, 0 when there was none.
    fn take_property(&self, window: Xid, property: Xid) -> (Xid, Vec<u8>) {
        self.bytes(window, property, true)
    }

    fn bytes(&self, window: Xid, property: Xid, delete: bool) -> (Xid, Vec<u8>) {
        self.property(window, property, delete, |data, format, count| {
            if format != 8 {
                return Vec::new();
            }
            // SAFETY: Xlib hands out `count` bytes.
            unsafe { std::slice::from_raw_parts(data, count) }.to_vec()
        })
        .unwrap_or_default()
    }

    fn property<R>(
        &self,
        window: Xid,
        property: Xid,
        delete: bool,
        read: impl FnOnce(*const u8, i32, usize) -> Vec<R>,
    ) -> Option<(Xid, Vec<R>)> {
        let (mut kind, mut format, mut count, mut left, mut data) = (0, 0, 0, 0, null_mut());
        // SAFETY: Xlib fills the results, which are copied before they are given back.
        unsafe {
            let status = (self.x.XGetWindowProperty)(
                self.display,
                window,
                property,
                0,
                (MAX_BYTES / 4) as c_long,
                delete.into(),
                0,
                &mut kind,
                &mut format,
                &mut count,
                &mut left,
                &mut data,
            );
            if status != 0 || kind == 0 {
                if !data.is_null() {
                    (self.x.XFree)(data.cast());
                }
                return None;
            }
            let values = if data.is_null() {
                Vec::new()
            } else {
                let values = read(data, format, count as usize);
                (self.x.XFree)(data.cast());
                values
            };
            Some((kind, values))
        }
    }
}

impl Window {
    /// Sends a message to the window of another program.
    pub(super) fn send(&self, to: Xid, kind: Xid, data: [c_long; 5]) {
        let mut event = XEvent {
            client: Client {
                header: Header {
                    kind: super::CLIENT_MESSAGE,
                    serial: 0,
                    sent: 1,
                    display: self.c.display,
                    window: to,
                },
                message_type: kind,
                format: 32,
                data,
            },
        };
        // SAFETY: the event lives for the call. A window that is gone is an ignored error.
        unsafe {
            (self.c.x.XSendEvent)(self.c.display, to, 0, 0, &mut event);
            (self.c.x.XFlush)(self.c.display);
        }
    }

    /// Replaces a property of 32-bit values.
    pub(super) fn set_property(&self, property: Xid, kind: Xid, values: &[c_ulong]) {
        // SAFETY: Xlib reads `len` longs for format 32.
        unsafe {
            (self.c.x.XChangeProperty)(
                self.c.display,
                self.id,
                property,
                kind,
                32,
                0,
                values.as_ptr().cast(),
                values.len() as i32,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_pictures_and_text_are_told_apart() {
        assert_eq!(
            read(Kind::Files, b"file:///tmp/a%20b\r\n".to_vec()),
            Ok(DropPayload::Files(vec!["/tmp/a b".into()]))
        );
        assert_eq!(
            read(Kind::Files, b"https://example.com/\r\n".to_vec()),
            Err(Some("https://example.com/".into()))
        );
        assert_eq!(read(Kind::Png, b"no picture".to_vec()), Err(None));
        assert_eq!(
            read(Kind::Text, "Grüße\0".as_bytes().to_vec()),
            Ok(DropPayload::Text("Grüße".into()))
        );
        assert_eq!(
            read(Kind::Latin1, vec![0xfc]),
            Ok(DropPayload::Text("ü".into()))
        );
        assert_eq!(read(Kind::Text, Vec::new()), Err(None));
    }

    #[test]
    fn a_drop_from_another_computer_cannot_select_a_local_file_of_the_same_name() {
        let address = "file://server.example.com/tmp/report.pdf";
        assert_eq!(
            read(Kind::Files, address.as_bytes().to_vec()),
            Err(Some(address.to_owned()))
        );
    }

    #[test]
    fn the_best_kind_offered_is_asked_for_first() {
        let next = std::cell::Cell::new(0);
        let names = Names::new(|_| {
            next.set(next.get() + 1);
            next.get()
        });
        let (files, png, text) = (names.kinds[0].0, names.kinds[1].0, names.kinds[3].0);
        let kinds: Vec<_> = names
            .wanted(&[999, text, png, files])
            .into_iter()
            .map(|(_, kind)| kind)
            .collect();
        assert_eq!(kinds, [Kind::Files, Kind::Png, Kind::Text]);
    }
}
