//! `TitleBar`: a custom-drawn title bar with the window title and window controls.
//!
//! Pair it with a [`WindowChrome`] whose `title_bar_height` is above zero: the native window
//! lets the content extend under the (transparent or removed) system title bar and this widget
//! fills the band. Close, minimize and maximize presses become
//! [`WindowControl`] requests on the window's [`WindowHandle`]. Presses on empty band are left
//! unhandled so the native host starts a window drag, and a double click toggles maximize.

use super::label;
use crate::platform::chrome::{
    CIRCLE_DIAMETER, CIRCLE_EDGE, CIRCLE_HIT, CIRCLE_HIT_COMPACT, ControlsSide, ControlsStyle,
    GLYPH_BUTTON_WIDTH, WindowChrome, WindowControl,
};
use crate::{
    Canvas, Color, Constraints, CornerRadii, Event, EventResponse, Key, LayoutNode, MouseButton,
    Point, Rect, Size, UiContext, Widget, WidgetId, WidgetRole, WindowHandle,
};

#[derive(Debug, Clone)]
struct ControlButton {
    id: WidgetId,
    control: WindowControl,
    name: &'static str,
    rect: Rect,
}

/// A custom title bar. See the [module documentation](self).
#[derive(Debug)]
pub struct TitleBar {
    id: WidgetId,
    title: String,
    chrome: WindowChrome,
    handle: WindowHandle,
    bounds: Rect,
    title_rect: Rect,
    buttons: Vec<ControlButton>,
    hovered: Option<usize>,
    pressed: Option<usize>,
    focus: Option<usize>,
}

impl TitleBar {
    /// Creates a title bar drawing `title` and the controls requested by `chrome`; control
    /// presses are sent to `handle`.
    #[must_use]
    pub fn new(title: impl Into<String>, chrome: WindowChrome, handle: WindowHandle) -> Self {
        Self {
            id: WidgetId::next(),
            title: title.into(),
            chrome,
            handle,
            bounds: Rect::ZERO,
            title_rect: Rect::ZERO,
            buttons: Vec::new(),
            hovered: None,
            pressed: None,
            focus: None,
        }
    }

    /// Replaces the title text.
    pub fn set_title(&mut self, title: impl Into<String>) {
        self.title = title.into();
    }

    /// Replaces the chrome (controls side, style, colour, height).
    pub fn set_chrome(&mut self, chrome: WindowChrome) {
        self.chrome = chrome;
        self.hovered = None;
        self.pressed = None;
        self.focus = None;
    }

    fn band_height(&self, ctx: &UiContext<'_>) -> f32 {
        if self.chrome.is_custom() {
            self.chrome.title_bar_height
        } else {
            ctx.control_height()
        }
    }

    /// Whether the middle button puts a maximized window back.
    fn restores(&self) -> bool {
        self.chrome.desktop_habits
            && self.chrome.drawn_style() == ControlsStyle::Glyphs
            && self.handle.is_maximized()
    }

    fn controls(&self) -> &'static [(WindowControl, &'static str)] {
        match self.chrome.drawn_style() {
            ControlsStyle::Glyphs
                if self.chrome.desktop_habits
                    && self.chrome.controls_side == ControlsSide::Left =>
            {
                Self::controls_for(ControlsStyle::Circles)
            }
            style => Self::controls_for(style),
        }
    }

    fn controls_for(style: ControlsStyle) -> &'static [(WindowControl, &'static str)] {
        match style {
            ControlsStyle::Circles => &[
                (WindowControl::Close, "Close window"),
                (WindowControl::Minimize, "Minimize window"),
                (WindowControl::ToggleMaximize, "Maximize window"),
            ],
            ControlsStyle::Glyphs => &[
                (WindowControl::Minimize, "Minimize window"),
                (WindowControl::ToggleMaximize, "Maximize window"),
                (WindowControl::Close, "Close window"),
            ],
            ControlsStyle::Native | ControlsStyle::Hidden => &[],
        }
    }

    fn background(&self, ctx: &UiContext<'_>) -> Color {
        self.chrome
            .title_bar_color
            .unwrap_or(ctx.theme.palette.surface)
    }

    /// Readable ink for the band: the theme text colour, then its opposite, and finally pure
    /// black or white for an arbitrary tint, whichever first reaches 4.5:1 (best otherwise).
    fn ink(&self, ctx: &UiContext<'_>) -> Color {
        let p = &ctx.theme.palette;
        let bg = self.background(ctx);
        [p.text, p.bg, Color::WHITE, Color::BLACK]
            .into_iter()
            .find(|c| c.contrast_ratio(bg) >= 4.5)
            .unwrap_or(p.text)
    }

    fn button_at(&self, pos: Point) -> Option<usize> {
        self.buttons
            .iter()
            .position(|b| b.rect.contains_half_open(pos))
    }

    fn activate(&self, index: usize) {
        if let Some(button) = self.buttons.get(index) {
            self.handle.request_control(button.control);
        }
    }
}

impl Widget for TitleBar {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = if c.max_width.is_finite() {
            c.max_width
        } else {
            c.min_width
        };
        c.constrain(Size::new(width, self.band_height(ctx)))
    }

    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let h = self.band_height(ctx).min(r.height);
        self.bounds = Rect::new(r.x, r.y, r.width, h);
        let style = self.chrome.drawn_style();
        let relative = self.chrome.controls_rect_for(r.width, ctx.compact);
        let controls = Rect::new(
            relative.x + r.x,
            relative.y + r.y,
            relative.width,
            relative.height,
        );
        self.buttons.clear();
        let list = self.controls();
        let restores = self.restores();
        let hit = if ctx.compact {
            CIRCLE_HIT_COMPACT
        } else {
            CIRCLE_HIT
        };
        let (start, step) = match style {
            ControlsStyle::Circles => (controls.x + CIRCLE_EDGE, hit),
            _ => (controls.x, GLYPH_BUTTON_WIDTH),
        };
        for (i, (control, name)) in list.iter().enumerate() {
            self.buttons.push(ControlButton {
                // Derived, so a screen reader keeps its place across layouts.
                id: self.id.derived(i as u32 + 1),
                control: *control,
                name: match control {
                    WindowControl::ToggleMaximize if restores => "Restore window",
                    _ => name,
                },
                rect: Rect::new(start + step * i as f32, self.bounds.y, step, h),
            });
        }
        // The title takes the band minus the control region (system or drawn).
        let reserved = if self.chrome.is_custom() {
            self.chrome.controls_rect_for(r.width, ctx.compact)
        } else {
            Rect::ZERO
        };
        let pad = ctx.theme.spacing.s3;
        let (left, right) = match self.chrome.controls_side {
            ControlsSide::Left => (reserved.width, 0.),
            ControlsSide::Right => (0., reserved.width),
        };
        self.title_rect = Rect::new(
            self.bounds.x + left + pad,
            self.bounds.y,
            (self.bounds.width - left - right - 2. * pad).max(0.),
            h,
        );
        let bg = self.background(ctx);
        let ink = self.ink(ctx);
        let mut node = LayoutNode::new(self.id, "TitleBar", WidgetRole::Container, self.bounds);
        if self.chrome.show_title && !self.title_rect.is_empty() {
            node.children.push(
                LayoutNode::new(
                    self.id.derived(0),
                    "Title",
                    WidgetRole::Text,
                    self.title_rect,
                )
                .with_contrast(ink, bg, false),
            );
        }
        for b in &self.buttons {
            node.children.push(
                LayoutNode::new(b.id, b.name, WidgetRole::Control, b.rect)
                    .with_interactive(true)
                    .with_contrast(ink, bg, true),
            );
        }
        node
    }

    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let bg = self.background(ctx);
        let ink = self.ink(ctx);
        c.fill_rect(self.bounds, bg);
        c.fill_rect(
            Rect::new(
                self.bounds.x,
                self.bounds.bottom() - t.focus_width * 0.5,
                self.bounds.width,
                t.focus_width * 0.5,
            ),
            p.border_subtle,
        );
        if self.chrome.show_title {
            label(
                c,
                self.title_rect,
                &self.title,
                t.type_scale.copy,
                ink,
                true,
            );
        }
        let style = self.chrome.drawn_style();
        for (i, b) in self.buttons.iter().enumerate() {
            let hot = self.hovered == Some(i) || self.pressed == Some(i);
            let center = b.rect.center();
            match style {
                ControlsStyle::Circles => {
                    let semantic = match b.control {
                        WindowControl::Close => p.danger,
                        WindowControl::Minimize => p.warning,
                        WindowControl::ToggleMaximize => p.success,
                    };
                    let fill = if hot { semantic } else { ink };
                    c.fill_circle(center, CIRCLE_DIAMETER * 0.5, fill.with_alpha(0.7));
                    if hot {
                        // The sign stays inside the circle with some of its color around it.
                        let half = CIRCLE_DIAMETER * 0.25;
                        glyph(c, b.control, center, half, p.bg, t.focus_width * 0.75);
                    }
                }
                _ => {
                    if hot {
                        let fill = if self.pressed == Some(i) {
                            p.press
                        } else if b.control == WindowControl::Close {
                            p.danger
                        } else {
                            p.hover
                        };
                        c.fill_rect(b.rect, fill);
                    }
                    let glyph_ink =
                        if hot && b.control == WindowControl::Close && self.pressed != Some(i) {
                            p.bg
                        } else {
                            ink
                        };
                    let restores = b.control == WindowControl::ToggleMaximize && self.restores();
                    if self.chrome.fine_glyphs {
                        fine_glyph(c, b.control, restores, center, glyph_ink);
                    } else if restores {
                        restore(c, center, t.spacing.s2, glyph_ink, t.focus_width);
                    } else {
                        glyph(c, b.control, center, t.spacing.s2, glyph_ink, t.focus_width);
                    }
                }
            }
            if self.focus == Some(i) && ctx.is_focus_visible(self.id) {
                c.draw_focus_ring(
                    b.rect.inset(crate::Insets::all(t.focus_offset.abs())),
                    CornerRadii::all(t.radii.sm),
                    t.focus_width,
                    0.,
                    p.focus,
                );
            }
        }
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *event {
            Event::PointerMove(pos) => {
                let hovered = self.button_at(pos);
                if hovered != self.hovered {
                    self.hovered = hovered;
                    return EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.button_at(pos) {
                    self.pressed = Some(i);
                    self.hovered = Some(i);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.pressed.take() {
                    if self.button_at(pos) == Some(i) {
                        self.activate(i);
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::MultiClick {
                pos,
                button: MouseButton::Left,
                count: 2,
                ..
            } if self.bounds.contains_half_open(pos) && self.button_at(pos).is_none() => {
                self.handle.request_control(WindowControl::ToggleMaximize);
                return EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost => {
                self.hovered = None;
                self.pressed = None;
                self.focus = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                let last = self.buttons.len().checked_sub(1);
                let Some(last) = last else {
                    return EventResponse::IGNORED;
                };
                match key {
                    Key::Tab | Key::ArrowRight | Key::ArrowLeft => {
                        let back = modifiers.shift && key == Key::Tab || key == Key::ArrowLeft;
                        let next = match (self.focus, back) {
                            (None, false) => Some(0),
                            (None, true) => Some(last),
                            (Some(i), false) => (i < last).then_some(i + 1),
                            (Some(i), true) => i.checked_sub(1),
                        };
                        if next.is_none() && key == Key::Tab {
                            self.focus = None;
                            return EventResponse {
                                release_focus: true,
                                needs_repaint: true,
                                ..EventResponse::IGNORED
                            };
                        }
                        if next.is_some() {
                            self.focus = next;
                        }
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::Enter | Key::Character(' ') => {
                        if let Some(i) = self.focus {
                            self.activate(i);
                            return EventResponse::HANDLED_REPAINT;
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        EventResponse::IGNORED
    }
}

/// Two windows, one behind the other: a maximized window goes back to its size.
fn restore(c: &mut Canvas<'_>, center: Point, half: f32, ink: Color, w: f32) {
    let back = half * 0.5;
    let (left, top) = (center.x - half, center.y - half);
    let (right, bottom) = (center.x + half, center.y + half);
    c.stroke_rounded_rect(
        Rect::new(left, top + back, 2. * half - back, 2. * half - back),
        CornerRadii::all(0.),
        w,
        ink,
    );
    // Of the one behind only its upper and right edges show.
    let (inner, edge) = (left + back, w * 0.5);
    for (a, b) in [
        ((inner, top + back), (inner, top + edge)),
        ((inner, top + edge), (right - edge, top + edge)),
        ((right - edge, top + edge), (right - edge, bottom - back)),
        ((right - edge, bottom - back), (right - back, bottom - back)),
    ] {
        c.draw_line(Point::new(a.0, a.1), Point::new(b.0, b.1), w, ink);
    }
}

/// The symbol as Windows draws it, see [`WindowChrome::with_fine_glyphs`]. Everything is counted in
/// physical pixels, so no edge falls between two of them and gets blurred.
fn fine_glyph(
    c: &mut Canvas<'_>,
    control: WindowControl,
    restores: bool,
    center: Point,
    ink: Color,
) {
    let scale = c.scale_factor();
    let whole = |v: f32| (v * scale).round().max(1.);
    let (size, line) = (whole(10.), whole(1.));
    let start = |v: f32| (v * scale - size * 0.5).round();
    let (x, y) = (start(center.x), start(center.y));
    let mut bar = |left: f32, top: f32, width: f32, height: f32| {
        let (x, y) = ((x + left) / scale, (y + top) / scale);
        c.fill_rect(Rect::new(x, y, width / scale, height / scale), ink);
    };
    match control {
        WindowControl::Minimize => bar(0., ((size - line) * 0.5).floor(), size, line),
        WindowControl::ToggleMaximize => {
            // The window in front leaves room for the one behind it.
            let back = if restores { whole(2.) } else { 0. };
            let side = size - back;
            bar(0., back, side, line);
            bar(0., size - line, side, line);
            bar(0., back + line, line, side - 2. * line);
            bar(side - line, back + line, line, side - 2. * line);
            if restores {
                // Of the one behind only its upper and right edges show.
                bar(back, 0., side, line);
                bar(size - line, line, line, side - line);
            }
        }
        WindowControl::Close => {
            let edge = line * 0.5;
            let at = |left: f32, top: f32| Point::new((x + left) / scale, (y + top) / scale);
            let (from, to) = (edge, size - edge);
            c.draw_line(at(from, from), at(to, to), line / scale, ink);
            c.draw_line(at(from, to), at(to, from), line / scale, ink);
        }
    }
}

fn glyph(c: &mut Canvas<'_>, control: WindowControl, center: Point, half: f32, ink: Color, w: f32) {
    match control {
        WindowControl::Minimize => c.draw_line(
            Point::new(center.x - half, center.y),
            Point::new(center.x + half, center.y),
            w,
            ink,
        ),
        WindowControl::ToggleMaximize => c.stroke_rounded_rect(
            Rect::new(center.x - half, center.y - half, 2. * half, 2. * half),
            CornerRadii::all(0.),
            w,
            ink,
        ),
        WindowControl::Close => {
            for (a, b) in [(-1., -1.), (-1., 1.)] {
                c.draw_line(
                    Point::new(center.x + a * half, center.y + b * half),
                    Point::new(center.x - a * half, center.y - b * half),
                    w,
                    ink,
                );
            }
        }
    }
}
