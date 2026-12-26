//! The number on the app's own icon: how many things wait for the person.
//!
//! | Platform | Where it shows |
//! |---|---|
//! | macOS | The label on the icon in the Dock |
//! | Windows | A small red disc on the button in the taskbar |
//! | Linux | The launcher, where the desktop has one that counts: KDE Plasma, Ubuntu's Dock, Dash to Dock (`com.canonical.Unity.LauncherEntry` on the session bus) |
//!
//! Everywhere else nothing shows and nothing fails, so an app keeps a [`Tray`](super::tray::Tray)
//! or a list of its own as well. [`AppBadge::fake`] is for tests and touches no desktop.

use std::sync::{Arc, Mutex, PoisonError};

#[cfg(unix)]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
pub(crate) mod windows;

/// Shows a count on the icon.
trait Backend: Send + Sync {
    /// Returns at once: what may wait for another program does so on a thread of its own.
    fn show(&self, count: usize);
}

/// The number on the app's icon. Zero shows none, and so does dropping it.
pub struct AppBadge {
    shown: Mutex<usize>,
    backend: Box<dyn Backend>,
}

impl AppBadge {
    fn over(backend: impl Backend + 'static) -> Self {
        Self {
            shown: Mutex::new(0),
            backend: Box::new(backend),
        }
    }

    /// The icon of this app. `desktop_id` is the name of its desktop entry on Linux without
    /// `.desktop`, by which the launcher knows the icon. The app shows its windows from
    /// [`run_window`](crate::run_window) or an executor of windows.
    #[must_use]
    pub fn new(desktop_id: &str) -> Self {
        #[cfg(target_os = "macos")]
        {
            let _ = desktop_id;
            Self::over(macos::Dock)
        }
        #[cfg(windows)]
        {
            let _ = desktop_id;
            Self::over(windows::Taskbar)
        }
        #[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
        {
            Self::over(linux::Launcher::new(desktop_id, None))
        }
        #[cfg(not(any(target_os = "macos", windows, all(unix, not(target_os = "ios")))))]
        {
            let _ = desktop_id;
            Self::fake().0
        }
    }

    /// Reports to the launcher over an explicit D-Bus connection (a private bus in tests).
    #[cfg(unix)]
    #[must_use]
    pub fn on_bus(desktop_id: &str, conn: super::dbus::Connection) -> Self {
        Self::over(linux::Launcher::new(desktop_id, Some(conn)))
    }

    /// A badge that exists only in memory, with a handle to read it.
    #[must_use]
    pub fn fake() -> (Self, FakeBadge) {
        let seen = FakeBadge::default();
        (Self::over(seen.clone()), seen)
    }

    /// Shows `count`. The system hears only of a change.
    pub fn set(&self, count: usize) {
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        if *shown != count {
            *shown = count;
            self.backend.show(count);
        }
    }
}

impl Drop for AppBadge {
    fn drop(&mut self) {
        self.set(0);
    }
}

/// What an [`AppBadge::fake`] was told.
#[derive(Clone, Default)]
pub struct FakeBadge(Arc<Mutex<Vec<usize>>>);

impl FakeBadge {
    /// Every number that was shown, in order.
    #[must_use]
    pub fn shown(&self) -> Vec<usize> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Backend for FakeBadge {
    fn show(&self, count: usize) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(count);
    }
}

/// The disc on a button of the Windows taskbar as `size` by `size` pixels of RGBA. Three digits
/// are too small to read there, so more than 99 reads "99+" as in other apps.
#[cfg_attr(not(windows), allow(dead_code))]
#[doc(hidden)]
#[must_use]
pub fn overlay(count: usize, size: u32) -> Vec<u8> {
    use crate::{Color, FontWeight, Pixmap, Point, Rect};
    let text = if count > 99 {
        "99+".to_owned()
    } else {
        count.to_string()
    };
    let side = size as f32;
    let mut picture = Pixmap::new(size, size, 1.);
    let mut canvas = picture.canvas();
    canvas.fill_circle(
        Point::new(side / 2., side / 2.),
        side / 2.,
        Color::rgb(0xc8, 0x1e, 0x1e),
    );
    let share = [0.8, 0.6, 0.45][text.len().clamp(1, 3) - 1];
    canvas.draw_text_centered(
        &text,
        Rect::new(-side, 0., side * 3., side),
        side * share,
        FontWeight::Bold,
        Color::WHITE,
    );
    drop(canvas);
    (0..size * size)
        .flat_map(|at| {
            let c = picture.pixel(at % size, at / size);
            [c.r, c.g, c.b, c.a]
        })
        .collect()
}
