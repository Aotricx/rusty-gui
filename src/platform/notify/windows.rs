//! Windows balloon notification through `Shell_NotifyIconW` (`NIF_INFO`), which Windows
//! 10/11 presents as a toast. A hidden message window owns a short-lived icon; clicking the
//! toast (`NIN_BALLOONUSERCLICK`) is reported as the `"default"` action. Used where the system's
//! notification service (`toast.rs`) is missing.

#![allow(clashing_extern_declarations)]

use super::{
    Backend, CloseReason, DEFAULT_ACTION, Notification, NotificationEvent, NotifyError, Slot,
};
use crate::platform::events::EventSink;
use crate::platform::tray::windows::{NotifyIconData, Shell_NotifyIconW};
use crate::platform::win32::{Handler, MessageWindow, destroy_icon, fill_wide, icon_from_rgba};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

const WM_APP_CALLBACK: u32 = 0x8001;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_INFO: u32 = 0x10;
const NIIF_NOSOUND: u32 = 0x10;
const NIN_BALLOONUSERCLICK: usize = 0x0405;
const NIN_BALLOONTIMEOUT: usize = 0x0404;
const WM_APP_SHOW: u32 = 0x8003;

struct Pending {
    token: String,
    slot: Option<Slot>,
}

struct Win {
    window: MessageWindow,
    queue: Arc<Mutex<VecDeque<(NotifyIconDataBox, Pending)>>>,
}

struct NotifyIconDataBox(NotifyIconData);
// SAFETY: plain data handed to the window thread, which is the only user.
unsafe impl Send for NotifyIconDataBox {}

/// The `Closed` event owed for `pending`; untracked notifications owe none.
fn closed(pending: &Pending, reason: CloseReason) -> Option<NotificationEvent> {
    pending.slot.is_some().then(|| NotificationEvent::Closed {
        token: pending.token.clone(),
        reason,
    })
}

/// The one way a balloon ends: removes its shell icon, destroys the `HICON` and reports.
fn retire(
    mut data: NotifyIconData,
    event: Option<NotificationEvent>,
    sink: &EventSink<NotificationEvent>,
) {
    // SAFETY: valid NOTIFYICONDATAW; deleting an icon that was never added only fails.
    unsafe { Shell_NotifyIconW(NIM_DELETE, &mut data) };
    if data.icon != 0 {
        destroy_icon(data.icon);
    }
    if let Some(event) = event {
        sink(event);
    }
}

pub(super) fn create(
    _app_name: &str,
    sink: EventSink<NotificationEvent>,
) -> Result<Box<dyn Backend>, NotifyError> {
    let queue: Arc<Mutex<VecDeque<(NotifyIconDataBox, Pending)>>> =
        Arc::new(Mutex::new(VecDeque::new()));
    let q = queue.clone();
    let window = MessageWindow::spawn("RustyGuiNotify", move |hwnd| {
        let mut current: Option<(NotifyIconData, Pending)> = None;
        let handler: Handler = Box::new(move |h, msg, _w, l| {
            if msg == WM_APP_SHOW {
                let next = q.lock().unwrap_or_else(|p| p.into_inner()).pop_front();
                if let Some((mut data, pending)) = next {
                    data.0.hwnd = hwnd;
                    if let Some((old, replaced)) = current.take() {
                        let closed = closed(&replaced, CloseReason::Programmatic);
                        retire(old, closed, &sink);
                    }
                    // SAFETY: valid NOTIFYICONDATAW for our window.
                    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &mut data.0) } != 0;
                    if added {
                        // SAFETY: as above.
                        unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut data.0) };
                        current = Some((data.0, pending));
                    } else {
                        let closed = closed(&pending, CloseReason::Unknown);
                        retire(data.0, closed, &sink);
                    }
                }
                return Some(0);
            }
            if msg == WM_APP_CALLBACK {
                let code = (l as usize) & 0xFFFF;
                if code == NIN_BALLOONUSERCLICK || code == NIN_BALLOONTIMEOUT {
                    if let Some((data, pending)) = current.take() {
                        let event = if code == NIN_BALLOONTIMEOUT {
                            closed(&pending, CloseReason::Expired)
                        } else {
                            pending
                                .slot
                                .is_some()
                                .then(|| NotificationEvent::Activated {
                                    token: pending.token.clone(),
                                    action: DEFAULT_ACTION.into(),
                                })
                        };
                        retire(data, event, &sink);
                    }
                }
                return Some(0);
            }
            if msg == 0x0010 {
                if let Some((data, pending)) = current.take() {
                    let closed = closed(&pending, CloseReason::Programmatic);
                    retire(data, closed, &sink);
                }
                let queued = std::mem::take(&mut *q.lock().unwrap_or_else(|p| p.into_inner()));
                for (data, pending) in queued {
                    let closed = closed(&pending, CloseReason::Programmatic);
                    retire(data.0, closed, &sink);
                }
            }
            let _ = h;
            None
        });
        Ok(handler)
    })
    .map_err(|e| NotifyError::Unavailable(e.to_string()))?;
    Ok(Box::new(Win { window, queue }))
}

impl Backend for Win {
    fn show(&self, n: &Notification, slot: Option<Slot>) -> Result<(), NotifyError> {
        let mut data = NotifyIconData::new(0, 2);
        data.flags = NIF_MESSAGE | NIF_ICON | NIF_INFO;
        data.callback = WM_APP_CALLBACK;
        data.icon = n
            .image
            .as_ref()
            .and_then(|i| icon_from_rgba(&i.rgba, i.width, i.height))
            .unwrap_or(0);
        // Without a text there is no balloon, however long its title is.
        if n.body.is_empty() {
            fill_wide(&mut data.info, &n.title);
        } else {
            fill_wide(&mut data.info, &n.body);
            fill_wide(&mut data.info_title, &n.title);
        }
        if !n.sound {
            data.info_flags |= NIIF_NOSOUND;
        }
        self.queue
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_back((
                NotifyIconDataBox(data),
                Pending {
                    token: n.token.clone(),
                    slot,
                },
            ));
        self.window.post(WM_APP_SHOW, 0, 0);
        Ok(())
    }

    fn name(&self) -> &'static str {
        "windows-balloon"
    }
}
