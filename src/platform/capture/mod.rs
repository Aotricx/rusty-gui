//! Screen and window capture into a [`Pixmap`].
//!
//! [`SystemScreen`] lists displays and windows (with bounds and owners) and captures the
//! whole screen, one display, one window or a region:
//!
//! | Platform | Backend | Status |
//! |---|---|---|
//! | macOS | CoreGraphics display and window images, `CGWindowListCopyWindowInfo` | live; needs Screen Recording permission ([`screen_capture_permitted`]) |
//! | Linux, X11 | runtime-loaded libX11 `XGetImage`, EWMH window list, XRandR monitors, XComposite for covered windows | compile-checked, live on a display |
//! | Linux, Wayland | `org.freedesktop.portal.Screenshot` over the in-crate D-Bus client | whole screen only |
//! | Windows | GDI `BitBlt` / `PrintWindow`, `EnumWindows`, `EnumDisplayMonitors` | compile-checked |
//!
//! Display and window bounds are in screen points (the platform's logical coordinates);
//! [`DisplayInfo::scale`] converts to pixels, and the returned [`Pixmap::scale_factor`]
//! records it. The [`ScreenSource`] trait lets tests and callers substitute a double;
//! [`capture_with`] derives screen and region captures from any source.

use crate::geometry::Rect;
use crate::paint::Pixmap;
use std::fmt;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod wayland;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
mod x11;

/// One connected display.
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayInfo {
    /// Platform display identifier, stable while the display stays connected.
    pub id: u32,
    /// Human-readable name.
    pub name: String,
    /// Position and size in screen points, in the global desktop space.
    pub bounds: Rect,
    /// Pixels per point.
    pub scale: f32,
    /// Whether this is the primary display.
    pub primary: bool,
}

/// One top-level window.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowInfo {
    /// Platform window identifier.
    pub id: u64,
    /// Window title, empty when the owner exposes none (or permission is missing).
    pub title: String,
    /// Name of the owning application.
    pub owner: String,
    /// Process id of the owner.
    pub owner_pid: u32,
    /// Position and size in screen points.
    pub bounds: Rect,
    /// Stacking layer (0 is a normal window; higher floats above).
    pub layer: i32,
    /// Whether the window is currently visible on a display.
    pub on_screen: bool,
}

/// What to capture.
#[derive(Debug, Clone, PartialEq)]
pub enum CaptureTarget {
    /// Every display, composed in desktop space.
    Screen,
    /// One display by [`DisplayInfo::id`].
    Display(u32),
    /// One window by [`WindowInfo::id`], even when covered where the platform allows.
    Window(u64),
    /// A rectangle in global screen points; the part outside every display is dropped.
    Region(Rect),
}

/// Why a capture failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// The OS denies screen capture to this process.
    PermissionDenied,
    /// No such display or window, or the region lies outside every display.
    NotFound,
    /// No capture backend is available (no display server, unsupported target).
    Unavailable(String),
    /// The backend failed.
    Failed(String),
}

impl fmt::Display for CaptureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PermissionDenied => f.write_str("screen capture permission denied"),
            Self::NotFound => f.write_str("no such display, window or region"),
            Self::Unavailable(why) => write!(f, "screen capture unavailable: {why}"),
            Self::Failed(why) => write!(f, "screen capture failed: {why}"),
        }
    }
}

impl std::error::Error for CaptureError {}

/// A source of displays, windows and pixels.
pub trait ScreenSource {
    /// Connected displays, primary first.
    ///
    /// # Errors
    /// [`CaptureError::Unavailable`] without a display server.
    fn displays(&self) -> Result<Vec<DisplayInfo>, CaptureError>;
    /// Top-level windows, front to back.
    ///
    /// # Errors
    /// [`CaptureError::Unavailable`] without a display server.
    fn windows(&self) -> Result<Vec<WindowInfo>, CaptureError>;
    /// Captures one display or one window. Sources implement only these two targets;
    /// use [`capture_with`] for [`CaptureTarget::Screen`] and [`CaptureTarget::Region`].
    ///
    /// # Errors
    /// See [`CaptureError`].
    fn capture_one(&self, target: &CaptureTarget) -> Result<Pixmap, CaptureError>;
}

/// Captures `target` from `source`: displays and windows directly, the screen and regions by
/// capturing the displays they cover and composing them at the highest display scale.
///
/// # Errors
/// See [`CaptureError`]; a region outside every display is [`CaptureError::NotFound`].
pub fn capture_with<S: ScreenSource + ?Sized>(
    source: &S,
    target: &CaptureTarget,
) -> Result<Pixmap, CaptureError> {
    let displays = match target {
        CaptureTarget::Display(_) | CaptureTarget::Window(_) => {
            return source.capture_one(target);
        }
        _ => source.displays()?,
    };
    let desktop = displays
        .iter()
        .map(|d| d.bounds)
        .reduce(union)
        .ok_or(CaptureError::NotFound)?;
    let area = match target {
        CaptureTarget::Region(r) => r.intersection(&desktop).ok_or(CaptureError::NotFound)?,
        _ => desktop,
    };
    if area.width <= 0.0 || area.height <= 0.0 {
        return Err(CaptureError::NotFound);
    }
    let scale = displays.iter().map(|d| d.scale).fold(1.0_f32, f32::max);
    let mut out = Pixmap::new(area.width.ceil() as u32, area.height.ceil() as u32, scale);
    let mut drew = false;
    for display in &displays {
        let Some(part) = display.bounds.intersection(&area) else {
            continue;
        };
        let shot = source.capture_one(&CaptureTarget::Display(display.id))?;
        let dest = Rect::new(part.x - area.x, part.y - area.y, part.width, part.height);
        let cropped = crop(
            &shot,
            Rect::new(
                part.x - display.bounds.x,
                part.y - display.bounds.y,
                part.width,
                part.height,
            ),
            display.scale,
        );
        blit(&mut out, &cropped, dest);
        drew = true;
    }
    if drew {
        Ok(out)
    } else {
        Err(CaptureError::NotFound)
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect::new(
        x,
        y,
        a.right().max(b.right()) - x,
        a.bottom().max(b.bottom()) - y,
    )
}

/// Copies the point-space `area` (relative to the pixmap's origin) out of `shot`.
fn crop(shot: &Pixmap, area: Rect, scale: f32) -> Pixmap {
    let x0 = ((area.x * scale).round() as i64).clamp(0, i64::from(shot.width)) as u32;
    let y0 = ((area.y * scale).round() as i64).clamp(0, i64::from(shot.height)) as u32;
    let x1 = (((area.right()) * scale).round() as i64).clamp(i64::from(x0), i64::from(shot.width))
        as u32;
    let y1 = (((area.bottom()) * scale).round() as i64).clamp(i64::from(y0), i64::from(shot.height))
        as u32;
    let (w, h) = ((x1 - x0).max(1), (y1 - y0).max(1));
    let mut out = Pixmap::with_physical_size(w, h, shot.scale_factor);
    for row in 0..(y1 - y0) {
        let src = (((y0 + row) * shot.width + x0) * 4) as usize;
        let dst = (row * w * 4) as usize;
        let len = ((x1 - x0) * 4) as usize;
        out.data[dst..dst + len].copy_from_slice(&shot.data[src..src + len]);
    }
    out
}

/// Draws `src` into `dest` (points). Same-scale blits copy pixels exactly.
fn blit(out: &mut Pixmap, src: &Pixmap, dest: Rect) {
    let dx = (dest.x * out.scale_factor).round() as i64;
    let dy = (dest.y * out.scale_factor).round() as i64;
    if (src.scale_factor - out.scale_factor).abs() < f32::EPSILON {
        for row in 0..i64::from(src.height) {
            let y = dy + row;
            if y < 0 || y >= i64::from(out.height) {
                continue;
            }
            let x_start = dx.max(0);
            let x_end = (dx + i64::from(src.width)).min(i64::from(out.width));
            if x_end <= x_start {
                continue;
            }
            let len = ((x_end - x_start) * 4) as usize;
            let s = ((row as usize) * src.width as usize + (x_start - dx) as usize) * 4;
            let d = ((y as usize) * out.width as usize + x_start as usize) * 4;
            out.data[d..d + len].copy_from_slice(&src.data[s..s + len]);
        }
    } else {
        out.canvas().draw_pixmap(src, dest, 1.0);
    }
}

/// The screen of this machine.
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemScreen;

impl SystemScreen {
    /// Creates the system source. No connection is held: each call connects as needed.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// The part of `display` that its panels, Dock, menu bar or taskbar leave free, in the points
    /// of [`DisplayInfo::bounds`]. The whole display where the desktop does not say, and on macOS
    /// away from the main thread.
    #[must_use]
    pub fn work_area(&self, display: &DisplayInfo) -> Rect {
        #[cfg(any(target_os = "macos", windows, target_os = "linux"))]
        return backend::work_area(display.bounds);
        #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
        display.bounds
    }

    /// Captures `target` ([`capture_with`] over the system backend). On a Wayland session
    /// without X the portal captures the whole desktop in one image: [`CaptureTarget::Screen`]
    /// and [`CaptureTarget::Region`] work (at scale 1), displays and windows are
    /// [`CaptureError::Unavailable`].
    ///
    /// # Errors
    /// See [`CaptureError`].
    pub fn capture(&self, target: &CaptureTarget) -> Result<Pixmap, CaptureError> {
        #[cfg(target_os = "linux")]
        if wayland::wayland_only() {
            return wayland::capture(target);
        }
        capture_with(self, target)
    }
}

impl ScreenSource for SystemScreen {
    fn displays(&self) -> Result<Vec<DisplayInfo>, CaptureError> {
        backend_displays()
    }
    fn windows(&self) -> Result<Vec<WindowInfo>, CaptureError> {
        backend_windows()
    }
    fn capture_one(&self, target: &CaptureTarget) -> Result<Pixmap, CaptureError> {
        backend_capture(target)
    }
}

#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(windows)]
use windows as backend;
#[cfg(target_os = "linux")]
use x11 as backend;

#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
fn backend_displays() -> Result<Vec<DisplayInfo>, CaptureError> {
    backend::displays()
}
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
fn backend_windows() -> Result<Vec<WindowInfo>, CaptureError> {
    backend::windows()
}
#[cfg(any(target_os = "macos", windows, target_os = "linux"))]
fn backend_capture(target: &CaptureTarget) -> Result<Pixmap, CaptureError> {
    backend::capture(target)
}
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn backend_displays() -> Result<Vec<DisplayInfo>, CaptureError> {
    Err(CaptureError::Unavailable("unsupported platform".into()))
}
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn backend_windows() -> Result<Vec<WindowInfo>, CaptureError> {
    backend_displays().map(|_| Vec::new())
}
#[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
fn backend_capture(_: &CaptureTarget) -> Result<Pixmap, CaptureError> {
    backend_displays().map(|_| Pixmap::new(1, 1, 1.0))
}

/// Whether this process may capture the screen. Always `true` except on macOS, where it
/// reads the Screen Recording grant without prompting.
#[must_use]
pub fn screen_capture_permitted() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::permitted()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

/// Asks the OS for screen capture permission and returns whether it is already granted.
/// On macOS this shows the system prompt the first time; elsewhere it returns `true`.
#[must_use]
pub fn request_screen_capture_access() -> bool {
    #[cfg(target_os = "macos")]
    {
        macos::request()
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}
