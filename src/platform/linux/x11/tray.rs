//! The icon in panels that know only the older tray of X11, such as i3bar and polybar. The panel
//! takes a small window of ours in (the System Tray and XEmbed specifications). It is there only
//! while no panel shows the newer kind of icon, so nobody sees two.
//!
//! These panels know no menus. Every press on the icon counts as the ordinary one.

use super::{
    BUTTON_RELEASE, CLIENT_MESSAGE, CONFIGURE, Client, Conn, EXPOSE, Handle, Header, PollFd,
    SetWindowAttributes, VisualInfo, WakePipe, XEvent, Xid, app_identity, class_property, poll,
};
use crate::platform::tray::{OlderPanel, TrayIcon};
use std::ffi::{CStr, c_long, c_ulong};
use std::ptr::null_mut;
use std::rc::Rc;
use std::sync::{
    Arc, Mutex, PoisonError,
    atomic::{AtomicBool, Ordering::SeqCst},
};

impl WakePipe {
    fn wait(&self) {
        let mut fds = [PollFd { fd: self.read, events: 1, revents: 0 }];
        // SAFETY: one descriptor, which stays open meanwhile.
        unsafe { poll(fds.as_mut_ptr().cast(), 1, -1) };
        self.drain();
    }
}

struct Shared {
    icon: Mutex<TrayIcon>,
    changed: AtomicBool,
    needed: AtomicBool,
    gone: AtomicBool,
    wake: WakePipe,
}

/// Our icon in such a panel, on a thread with a connection of its own.
pub(in crate::platform) struct Older(Arc<Shared>);

impl Older {
    /// `None` without an X11 display.
    pub(in crate::platform) fn start(
        icon: &TrayIcon,
        pressed: impl Fn() + Send + 'static,
    ) -> Option<Self> {
        std::env::var_os("DISPLAY").filter(|name| !name.is_empty())?;
        let shared = Arc::new(Shared {
            icon: Mutex::new(icon.clone()),
            changed: AtomicBool::new(false),
            needed: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            wake: WakePipe::new().ok()?,
        });
        let ours = shared.clone();
        let run = move || {
            // Most desktops never need it, so nothing is opened for them.
            while !ours.needed.load(SeqCst) && !ours.gone.load(SeqCst) {
                ours.wake.wait();
            }
            if ours.gone.load(SeqCst) {
                return;
            }
            if let Ok(conn) = Conn::open() {
                run(&conn, &ours, &pressed);
            }
        };
        let thread = std::thread::Builder::new().name("older-tray".into());
        thread.spawn(run).ok().map(|_| Self(shared))
    }
}

impl OlderPanel for Older {
    fn needed(&self, needed: bool) {
        self.0.needed.store(needed, SeqCst);
        self.0.wake.poke();
    }
    fn show(&self, icon: &TrayIcon) {
        *self.0.icon.lock().unwrap_or_else(PoisonError::into_inner) = icon.clone();
        self.0.changed.store(true, SeqCst);
        self.0.wake.poke();
    }
}

impl Drop for Older {
    fn drop(&mut self) {
        self.0.gone.store(true, SeqCst);
        self.0.wake.poke();
    }
}

/// Looks after the icon until nobody wants it any more. The windows end with the connection.
fn run(conn: &Rc<Conn>, shared: &Shared, pressed: &dyn Fn()) {
    let name = format!("_NET_SYSTEM_TRAY_S{}", conn.screen);
    let Ok(name) = std::ffi::CString::new(name) else {
        return;
    };
    let tray = conn.named(&name);
    let mut panel = 0;
    let mut icon: Option<Docked> = None;
    while !shared.gone.load(SeqCst) {
        // The root window tells of a new panel, and a panel of its end. Both wake this loop.
        let now = if shared.needed.load(SeqCst) {
            // SAFETY: a plain call on a live connection.
            unsafe { (conn.x.XGetSelectionOwner)(conn.display, tray) }
        } else {
            0
        };
        if now != panel {
            panel = now;
            icon = None;
            if panel != 0 {
                icon = Docked::into(conn, panel);
            }
        }
        let mut paint = shared.changed.swap(false, SeqCst);
        // SAFETY: plain calls on a live connection; Xlib fills the event in.
        while unsafe { (conn.x.XPending)(conn.display) } > 0 {
            let mut event = XEvent { pad: [0; 24] };
            // SAFETY: as above. Every event begins with its kind and a header.
            let (kind, window) = unsafe {
                (conn.x.XNextEvent)(conn.display, &mut event);
                (event.kind, event.header.window)
            };
            let Some(icon) = icon.as_mut().filter(|icon| icon.window == window) else {
                continue;
            };
            match kind {
                EXPOSE => paint = true,
                CONFIGURE => {
                    // SAFETY: this kind of event has these fields.
                    let size = unsafe { (event.configure.width, event.configure.height) };
                    icon.size = (size.0.max(1) as u32, size.1.max(1) as u32);
                    paint = true;
                }
                BUTTON_RELEASE => {
                    // SAFETY: as above. The wheel counts as buttons from 4 on.
                    if unsafe { event.input.detail } <= 3 {
                        pressed();
                    }
                }
                _ => {}
            }
        }
        if let (true, Some(docked)) = (paint, &icon) {
            docked.paint(&shared.icon.lock().unwrap_or_else(PoisonError::into_inner));
        }
        // SAFETY: two descriptors that stay open meanwhile. What came in with an answer waits in
        // the queue of Xlib and not at the descriptor, so the queue is looked at last.
        unsafe {
            if (conn.x.XPending)(conn.display) == 0 {
                let watch = |fd| PollFd { fd, events: 1, revents: 0 };
                let mut fds = [
                    watch((conn.x.XConnectionNumber)(conn.display)),
                    watch(shared.wake.read),
                ];
                poll(fds.as_mut_ptr().cast(), 2, -1);
                // A panel or its X server that is gone for good leaves nothing to wait for.
                if fds[0].revents & !1 != 0 {
                    return;
                }
            }
        }
        shared.wake.drain();
    }
}

impl Conn {
    fn named(&self, name: &CStr) -> Xid {
        // SAFETY: a plain call on a live connection.
        unsafe { (self.x.XInternAtom)(self.display, name.as_ptr(), 0) }
    }
}

/// Our window in the panel.
struct Docked {
    conn: Rc<Conn>,
    window: Xid,
    gc: Handle,
    size: (u32, u32),
    /// The panel mixes our window with what is behind it. Others show it as it is.
    mixed: bool,
}

impl Docked {
    fn into(conn: &Rc<Conn>, panel: Xid) -> Option<Self> {
        const SIZE: u32 = 24;
        let (x, display) = (&conn.x, conn.display);
        let wanted = conn.longs(panel, conn.named(c"_NET_SYSTEM_TRAY_VISUAL"));
        // SAFETY: plain calls on a live connection with structures that live as long as each call.
        // The properties are two longs and `class.len()` bytes, as their formats say.
        unsafe {
            let mut info = std::mem::zeroed::<VisualInfo>();
            let mixed = (x.XMatchVisualInfo)(display, conn.screen, 32, 4, &mut info) != 0
                && wanted.first() == Some(&info.visual_id);
            let mut with = std::mem::zeroed::<SetWindowAttributes>();
            // Exposure, changes of size, and the buttons.
            with.event_mask = (1 << 15) | (1 << 17) | (1 << 2) | (1 << 3);
            let (depth, visual, mask) = if mixed {
                with.colormap = (x.XCreateColormap)(display, conn.root, info.visual, 0);
                // CWBackPixel | CWBorderPixel | CWColormap
                (32, info.visual, (1 << 1) | (1 << 3) | (1 << 13))
            } else {
                // ParentRelative: the picture of the panel goes on behind the icon.
                with.background_pixmap = 1;
                let visual = (x.XDefaultVisual)(display, conn.screen);
                ((x.XDefaultDepth)(display, conn.screen), visual, 1)
            };
            let window = (x.XCreateWindow)(
                display, conn.root, 0, 0, SIZE, SIZE, 0, depth, 1, visual, mask | (1 << 11), &mut with,
            );
            if window == 0 {
                return None;
            }
            let class = class_property(&app_identity().id);
            let put = |name: &CStr, kind: Xid, format: i32, data: *const u8, count: usize| {
                let name = conn.named(name);
                (x.XChangeProperty)(display, window, name, kind, format, 0, data, count as i32);
            };
            put(c"WM_CLASS", 31, 8, class.as_ptr(), class.len());
            // Version 0, and the panel is to show it.
            let embed: [c_long; 2] = [0, 1];
            let kind = conn.named(c"_XEMBED_INFO");
            put(c"_XEMBED_INFO", kind, 32, embed.as_ptr().cast(), 2);
            // The end of the panel is told to who asks for it.
            (x.XSelectInput)(display, panel, 1 << 17);
            let mut ask = XEvent {
                client: Client {
                    header: Header { kind: CLIENT_MESSAGE, serial: 0, sent: 1, display, window: panel },
                    message_type: conn.named(c"_NET_SYSTEM_TRAY_OPCODE"),
                    format: 32,
                    // Now, SYSTEM_TRAY_REQUEST_DOCK, and who.
                    data: [0, 0, window as c_long, 0, 0],
                },
            };
            (x.XSendEvent)(display, panel, 0, 0, &mut ask);
            (x.XFlush)(display);
            Some(Self {
                conn: conn.clone(),
                window,
                gc: (x.XCreateGC)(display, window, 0, null_mut()),
                size: (SIZE, SIZE),
                mixed,
            })
        }
    }

    fn paint(&self, icon: &TrayIcon) {
        const EVERY_PLANE: c_ulong = !0;
        const WHOLE_PIXELS: i32 = 2;
        let (x, display, (width, height)) = (&self.conn.x, self.conn.display, self.size);
        let mut bgra = vec![0; width as usize * height as usize * 4];
        // SAFETY: plain calls on a live connection. Rows are read only as long as the picture says
        // they are, and ours holds `width * height` pixels of four bytes, which the image lets go
        // of before it is destroyed.
        unsafe {
            if self.gc.is_null() {
                return;
            }
            (x.XClearWindow)(display, self.window);
            if !self.mixed {
                let under = (x.XGetImage)(
                    display, self.window, 0, 0, width, height, EVERY_PLANE, WHOLE_PIXELS,
                );
                if !under.is_null() {
                    let stride = (*under).stride as usize;
                    if (*under).bpp == 32 && (*under).order == 0 && !(*under).data.is_null() {
                        let row = width as usize * 4;
                        for (y, to) in bgra.chunks_exact_mut(row).enumerate() {
                            let from = (*under).data.cast::<u8>().add(y * stride);
                            to.copy_from_slice(std::slice::from_raw_parts(from, row));
                        }
                    }
                    (x.XDestroyImage)(under);
                }
            }
            lay_over(&mut bgra, self.size, icon);
            let depth = if self.mixed {
                32
            } else {
                (x.XDefaultDepth)(display, self.conn.screen) as u32
            };
            let image = (x.XCreateImage)(
                display, null_mut(), depth, WHOLE_PIXELS, 0, null_mut(), width, height, 32, 0,
            );
            if !image.is_null() {
                if (*image).bpp == 32 {
                    (*image).order = 0;
                    (*image).data = bgra.as_mut_ptr().cast();
                    (x.XPutImage)(display, self.window, self.gc, image, 0, 0, 0, 0, width, height);
                    (*image).data = null_mut();
                }
                (x.XDestroyImage)(image);
            }
            (x.XFlush)(display);
        }
    }
}

impl Drop for Docked {
    fn drop(&mut self) {
        // SAFETY: both are ours and used by nobody after this.
        unsafe {
            if !self.gc.is_null() {
                (self.conn.x.XFreeGC)(self.conn.display, self.gc);
            }
            (self.conn.x.XDestroyWindow)(self.conn.display, self.window);
            (self.conn.x.XFlush)(self.conn.display);
        }
    }
}

/// Lays the icon over a picture (blue, green, red, alpha), as large as it fits and in the middle.
/// Every pixel is the mean of those of the icon that fall on it.
fn lay_over(bgra: &mut [u8], (width, height): (u32, u32), icon: &TrayIcon) {
    let fits = (f64::from(width) / f64::from(icon.width))
        .min(f64::from(height) / f64::from(icon.height));
    let (w, h) = (
        (f64::from(icon.width) * fits).round().max(1.) as u32,
        (f64::from(icon.height) * fits).round().max(1.) as u32,
    );
    let (left, top) = (width.saturating_sub(w) / 2, height.saturating_sub(h) / 2);
    let part = |at: u32, of: u32, all: u32| {
        let from = at * all / of;
        from..((at + 1) * all).div_ceil(of).clamp(from + 1, all.max(from + 1))
    };
    for y in 0..h.min(height) {
        for x in 0..w.min(width) {
            let (mut sum, mut count) = ([0u32; 4], 0);
            for from_y in part(y, h, icon.height) {
                for from_x in part(x, w, icon.width) {
                    let at = (from_y * icon.width + from_x) as usize * 4;
                    let Some(&[r, g, b, a]) = icon.rgba.get(at..at + 4) else {
                        continue;
                    };
                    let a = u32::from(a);
                    for (sum, c) in sum.iter_mut().zip([b, g, r, 255]) {
                        *sum += u32::from(c) * a;
                    }
                    count += 1;
                }
            }
            let at = ((top + y) * width + left + x) as usize * 4;
            let Some(to) = bgra.get_mut(at..at + 4).filter(|_| count > 0) else {
                continue;
            };
            let covered = sum[3] / count; // 0 to 255 * 255
            for (to, sum) in to.iter_mut().zip(sum) {
                let below = u32::from(*to) * (255 * 255 - covered) / (255 * 255);
                *to = (sum / count / 255 + below).min(255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_fits_a_panel_of_any_height_and_shows_it_through() {
        // Red on the left, nothing on the right.
        let half = |n: u32| if n % 64 < 32 { [255, 0, 0, 255] } else { [0; 4] };
        let icon = TrayIcon::from_rgba(64, 64, (0..64 * 64).flat_map(half).collect()).expect("icon");
        for (width, height) in [(16, 16), (24, 24), (30, 22), (100, 40)] {
            let mut panel = [200, 100, 50, 255].repeat((width * height) as usize);
            lay_over(&mut panel, (width, height), &icon);
            let at = |x: u32, y: u32| {
                let i = ((y * width + x) * 4) as usize;
                [panel[i], panel[i + 1], panel[i + 2], panel[i + 3]]
            };
            let (middle, side) = (width / 2, width.min(height));
            assert_eq!(at(middle - side / 4, height / 2), [0, 0, 255, 255], "{width}x{height}");
            assert_eq!(at(middle + side / 4, height / 2), [200, 100, 50, 255]);
        }
    }

    #[test]
    fn a_panel_that_mixes_gets_colours_already_weighed_with_their_cover() {
        let icon = TrayIcon::from_rgba(1, 1, vec![255, 0, 0, 128]).expect("icon");
        let mut bgra = vec![0; 4];
        lay_over(&mut bgra, (1, 1), &icon);
        assert_eq!(bgra, [0, 0, 128, 128]);
    }
}
