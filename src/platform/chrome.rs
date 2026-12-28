//! Window chrome: title bar height, window-control placement and style, title bar colour and
//! title visibility, plus the window-control requests a custom title bar can issue.
//!
//! A [`WindowChrome`] is part of [`WindowConfig`](super::WindowConfig) and can be replaced at
//! runtime with [`WindowHandle::set_chrome`](super::WindowHandle::set_chrome). The window
//! title is a separate runtime setter, [`WindowHandle::set_title`](super::WindowHandle::set_title).
//!
//! # What each platform does
//!
//! | | `title_bar_height == 0` (native bar) | `title_bar_height > 0` (custom bar) |
//! |---|---|---|
//! | **macOS** (live) | System title bar. `title_bar_color` tints it (transparent title bar over the window colour). `show_title` hides the title text. | Content extends under a transparent title bar (`fullSizeContentView`). The three system traffic lights are repositioned inside the band, vertically centred, on `controls_side`; [`ControlsStyle::Hidden`], [`Circles`](ControlsStyle::Circles) and [`Glyphs`](ControlsStyle::Glyphs) hide them so a [`TitleBar`](crate::widgets::TitleBar) draws the controls. Presses on band area the widget does not handle drag the window. |
//! | **Windows** (live on Windows 11) | System caption. `title_bar_color` is applied with `DWMWA_CAPTION_COLOR` where the OS supports it (Windows 11); `controls_side` and `controls_style` are ignored (the system always draws its caption buttons on the right). | Frameless window (`WS_POPUP \| WS_THICKFRAME`); the app draws the controls with a [`TitleBar`](crate::widgets::TitleBar). A mouse or a finger on unhandled band area moves the window, a double click maximizes it or puts it back. |
//! | **Linux/X11** (live on a window manager that honours `_MOTIF_WM_HINTS`) | System decorations. `title_bar_color` and `controls_*` are ignored (the window manager owns them). | Undecorated window (`_MOTIF_WM_HINTS`); the app draws the controls with a [`TitleBar`](crate::widgets::TitleBar). Presses on unhandled band area start a `_NET_WM_MOVERESIZE` move. |
//!
//! `show_title` only changes native title text on macOS; on the other platforms the title
//! stays in the native caption, and a custom bar draws it only when `show_title` is set.

use crate::{Color, Point, Rect};

/// Which window edge holds the window controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ControlsSide {
    /// Controls at the leading (left) edge, the macOS convention.
    Left,
    /// Controls at the trailing (right) edge, the Windows and Linux convention.
    Right,
}

impl Default for ControlsSide {
    fn default() -> Self {
        if cfg!(target_os = "macos") {
            Self::Left
        } else {
            Self::Right
        }
    }
}

/// How the close / minimize / maximize controls look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ControlsStyle {
    /// The platform's own look: system traffic lights on macOS (when the system draws them),
    /// glyph caption buttons elsewhere.
    #[default]
    Native,
    /// Three round traffic-light dots drawn by [`TitleBar`](crate::widgets::TitleBar).
    Circles,
    /// Three rectangular caption buttons with line glyphs drawn by
    /// [`TitleBar`](crate::widgets::TitleBar).
    Glyphs,
    /// No window controls at all.
    Hidden,
}

/// A window operation a custom title bar can request through
/// [`WindowHandle::request_control`](super::WindowHandle::request_control).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WindowControl {
    /// Close the window.
    Close,
    /// Minimize (iconify) the window.
    Minimize,
    /// Zoom / maximize, or restore when already maximized.
    ToggleMaximize,
}

/// Pending runtime window changes drained by a backend with
/// [`WindowHandle::take_updates`](super::WindowHandle::take_updates).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WindowUpdates {
    /// Latest requested title, if one was set since the last drain.
    pub title: Option<String>,
    /// Latest requested chrome, if one was set since the last drain.
    pub chrome: Option<WindowChrome>,
    /// Window-control requests in the order they were issued.
    pub controls: Vec<WindowControl>,
}

impl WindowUpdates {
    /// Folds `later` into `self`: the newest title and chrome win, controls accumulate.
    pub fn absorb(&mut self, later: Self) {
        if later.title.is_some() {
            self.title = later.title;
        }
        if later.chrome.is_some() {
            self.chrome = later.chrome;
        }
        self.controls.extend(later.controls);
    }

    /// Whether nothing is pending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.title.is_none() && self.chrome.is_none() && self.controls.is_empty()
    }
}

/// Diameter of a traffic-light dot, in logical pixels.
pub const CIRCLE_DIAMETER: f32 = 12.;
/// Space between the window edge and the first traffic-light hit target.
pub const CIRCLE_EDGE: f32 = 6.;
/// Width of one rectangular caption button.
pub const GLYPH_BUTTON_WIDTH: f32 = 46.;
/// Width of one traffic-light hit target on desktop (touch windows use 44).
pub const CIRCLE_HIT: f32 = 24.;
/// Width of one traffic-light hit target in compact (touch) windows.
pub const CIRCLE_HIT_COMPACT: f32 = 44.;

/// Window chrome configuration. See the [module documentation](self) for per-platform behaviour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WindowChrome {
    /// Height of a custom title bar band in logical pixels; `0.0` keeps the system title bar.
    /// The window content extends under the band, which the app (or a
    /// [`TitleBar`](crate::widgets::TitleBar)) draws.
    pub title_bar_height: f32,
    /// Edge holding the window controls.
    pub controls_side: ControlsSide,
    /// Look of the window controls.
    pub controls_style: ControlsStyle,
    /// Title bar colour; `None` follows the theme.
    pub title_bar_color: Option<Color>,
    /// Whether the title text is shown.
    pub show_title: bool,
    /// Habits of Linux desktops, see [`Self::with_desktop_habits`].
    pub desktop_habits: bool,
    /// Symbols of the size and line of Windows, see [`Self::with_fine_glyphs`].
    pub fine_glyphs: bool,
}

impl Default for WindowChrome {
    fn default() -> Self {
        Self {
            title_bar_height: 0.,
            controls_side: ControlsSide::default(),
            controls_style: ControlsStyle::Native,
            title_bar_color: None,
            show_title: true,
            desktop_habits: false,
            fine_glyphs: cfg!(windows),
        }
    }
}

impl WindowChrome {
    /// The system title bar with default controls.
    #[must_use]
    pub fn native() -> Self {
        Self::default()
    }

    /// A custom title bar band of `height` logical pixels. Negative and non-finite heights
    /// fall back to the system title bar.
    #[must_use]
    pub fn custom(height: f32) -> Self {
        Self::default().with_title_bar_height(height)
    }

    /// Sets the custom band height (see [`Self::custom`] for sanitising).
    #[must_use]
    pub fn with_title_bar_height(mut self, height: f32) -> Self {
        self.title_bar_height = if height.is_finite() && height > 0. {
            height
        } else {
            0.
        };
        self
    }

    /// Sets the controls side.
    #[must_use]
    pub fn with_controls_side(mut self, side: ControlsSide) -> Self {
        self.controls_side = side;
        self
    }

    /// Sets the controls style.
    #[must_use]
    pub fn with_controls_style(mut self, style: ControlsStyle) -> Self {
        self.controls_style = style;
        self
    }

    /// Sets the title bar colour (`None` follows the theme).
    #[must_use]
    pub fn with_title_bar_color(mut self, color: Option<Color>) -> Self {
        self.title_bar_color = color;
        self
    }

    /// Shows or hides the title text.
    #[must_use]
    pub fn with_show_title(mut self, show: bool) -> Self {
        self.show_title = show;
        self
    }

    /// Draws [`Glyphs`](ControlsStyle::Glyphs) the way windows of Linux desktops do: while the
    /// window is maximized the middle button shows that it goes back to its size, and Close is at
    /// the corner of the window on either side.
    #[must_use]
    pub fn with_desktop_habits(mut self, on: bool) -> Self {
        self.desktop_habits = on;
        self
    }

    /// Draws the symbols of [`Glyphs`](ControlsStyle::Glyphs) as Windows does: 10 logical pixels
    /// wide with a line of one, on whole physical pixels at every scale. On by default on Windows
    /// only. Without it they are 16 wide with the line of the theme's focus ring.
    #[must_use]
    pub fn with_fine_glyphs(mut self, on: bool) -> Self {
        self.fine_glyphs = on;
        self
    }

    /// Whether the app draws the title bar (`title_bar_height > 0`).
    #[must_use]
    pub fn is_custom(&self) -> bool {
        self.title_bar_height > 0.
    }

    /// The style actually drawn by a [`TitleBar`](crate::widgets::TitleBar): `Native` resolves
    /// to [`Glyphs`](ControlsStyle::Glyphs), except on macOS where it means the system lights
    /// (which a `TitleBar` does not draw, see [`Self::system_controls`]).
    #[must_use]
    pub fn drawn_style(&self) -> ControlsStyle {
        match self.controls_style {
            ControlsStyle::Native if cfg!(target_os = "macos") => ControlsStyle::Hidden,
            ControlsStyle::Native => ControlsStyle::Glyphs,
            other => other,
        }
    }

    /// Whether the operating system draws the window controls itself: macOS with a native
    /// style, or any platform with a system title bar.
    #[must_use]
    pub fn system_controls(&self) -> bool {
        !self.is_custom()
            || (cfg!(target_os = "macos") && self.controls_style == ControlsStyle::Native)
    }

    /// The custom title bar band for a window `width` logical pixels wide, or an empty
    /// rectangle for a system title bar.
    #[must_use]
    pub fn title_bar_rect(&self, width: f32) -> Rect {
        if self.is_custom() {
            Rect::new(0., 0., width.max(0.), self.title_bar_height)
        } else {
            Rect::ZERO
        }
    }

    /// Width reserved for the window controls inside a custom band (system or drawn) on a
    /// desktop-density window. See [`Self::controls_width`].
    #[must_use]
    pub fn reserved_width(&self) -> f32 {
        self.controls_width(false)
    }

    /// Width of the controls region; `compact` (touch) windows use larger hit targets for
    /// traffic-light dots.
    #[must_use]
    pub fn controls_width(&self, compact: bool) -> f32 {
        if !self.is_custom() {
            return 0.;
        }
        let style = if self.system_controls() {
            ControlsStyle::Circles
        } else {
            self.drawn_style()
        };
        match style {
            ControlsStyle::Circles => {
                2. * CIRCLE_EDGE
                    + 3. * if compact {
                        CIRCLE_HIT_COMPACT
                    } else {
                        CIRCLE_HIT
                    }
            }
            ControlsStyle::Glyphs => 3. * GLYPH_BUTTON_WIDTH,
            ControlsStyle::Native | ControlsStyle::Hidden => 0.,
        }
    }

    /// The rectangle holding the window controls inside the band of a window `width` wide.
    #[must_use]
    pub fn controls_rect(&self, width: f32) -> Rect {
        self.controls_rect_for(width, false)
    }

    /// [`Self::controls_rect`] for a desktop (`compact == false`) or touch window.
    #[must_use]
    pub fn controls_rect_for(&self, width: f32, compact: bool) -> Rect {
        let w = self.controls_width(compact);
        let x = match self.controls_side {
            ControlsSide::Left => 0.,
            ControlsSide::Right => (width - w).max(0.),
        };
        Rect::new(x, 0., w, self.title_bar_height)
    }

    /// Whether `pos` lies in the custom band (where unhandled presses drag the window).
    #[must_use]
    pub fn in_title_bar(&self, pos: Point, width: f32) -> bool {
        self.is_custom() && self.title_bar_rect(width).contains_half_open(pos)
    }
}
