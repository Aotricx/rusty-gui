//! Illustrated data panels with explicit navigation. Time always comes from the app.
use super::line_label;
use crate::{AccessAction, LivePoliteness, prelude::*, untrusted::display_text};

mod clock;
pub use clock::*;
mod daylight;
pub use daylight::*;
mod tide;
pub use tide::*;
mod garden;
pub use garden::*;
mod episode;
pub use episode::*;
mod photo;
pub use photo::*;
mod seats;
pub use seats::*;
mod score;
pub use score::*;
mod weather;
pub use weather::{Forecast, Sky, TemperatureUnit, WeatherPanel};

/// One reading in a [ScenePanel]. Supply a short heading, full spoken description
/// and a drawing. Drawings are clipped to the area above the heading.
pub trait ScenePage {
    /// Singular noun for the previous and next commands.
    const NAME: &'static str;
    /// Summary below the drawing.
    fn heading(&self) -> String;
    /// Supporting information below the heading.
    fn detail(&self) -> String;
    /// Accessible summary, including any information inside the drawing.
    fn description(&self) -> String {
        format!("{}, {}", self.heading(), self.detail())
    }
    /// Additional room below the illustration, for example for a score breakdown.
    fn extra_height(&self, _width: f32, _theme: &Theme) -> f32 {
        0.
    }
    /// Draws this reading in logical coordinates.
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme);
}

/// A collection that shows one illustrated reading at a time. Navigation wraps.
/// A single reading stands alone without controls.
pub struct ScenePanel<T> {
    pages: Vec<T>,
    at: usize,
    changed: Option<usize>,
    nav: ActionStrip,
    bounds: Rect,
}
impl<T: ScenePage> ScenePanel<T> {
    /// Starts at the first page.
    pub fn new(pages: impl IntoIterator<Item = T>) -> Self {
        Self {
            pages: pages.into_iter().collect(),
            at: 0,
            changed: None,
            bounds: Rect::ZERO,
            nav: ActionStrip::new()
                .action(
                    "back",
                    &format!("Previous {}", T::NAME),
                    Some(IconName::ChevronLeft),
                    false,
                )
                .action(
                    "next",
                    &format!("Next {}", T::NAME),
                    Some(IconName::ChevronRight),
                    false,
                ),
        }
    }
    /// Replaces the readings, retaining the current index where possible.
    pub fn set_pages(&mut self, pages: impl IntoIterator<Item = T>) {
        self.pages = pages.into_iter().collect();
        self.select(self.at);
    }
    /// Shows this zero-based index, clamped to the last page.
    pub fn select(&mut self, index: usize) {
        self.at = index.min(self.pages.len().saturating_sub(1));
        self.changed = None;
    }
    /// The visible reading, absent for an empty collection.
    pub fn current(&self) -> Option<&T> {
        self.pages.get(self.at)
    }
    /// Returns and consumes the index last selected by the user.
    pub fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }
    fn turn(&mut self, forward: bool) {
        let n = self.pages.len();
        self.at = if forward {
            (self.at + 1) % n
        } else {
            (self.at + n - 1) % n
        };
        self.changed = Some(self.at);
    }
    fn extra(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        if self.pages.len() > 1 && width < ctx.theme.type_scale.heading * 18. {
            ctx.control_height() + ctx.theme.spacing.s2
        } else {
            0.
        }
    }
    fn footer(&self, ctx: &UiContext<'_>) -> Rect {
        let t = ctx.theme;
        let r = self.bounds.inset(Insets::all(t.spacing.s4));
        let h = ctx
            .control_height()
            .max(t.type_scale.heading + t.type_scale.copy + t.spacing.s3);
        Rect::new(
            r.x,
            r.bottom() - h - self.extra(self.bounds.width, ctx),
            r.width,
            h,
        )
    }
    fn buttons(&self, ctx: &UiContext<'_>) -> Rect {
        let f = self.footer(ctx);
        let h = ctx.control_height();
        let width = if self.pages.len() > 1 {
            h * 2. + ctx.theme.spacing.touch_gap
        } else {
            0.
        };
        let extra = self.extra(self.bounds.width, ctx);
        let y = if extra > 0. {
            f.bottom() + extra - h
        } else {
            f.center().y - h * 0.5
        };
        Rect::new(f.right() - width, y, width, h)
    }
    fn paint_content(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let r = self.bounds;
        let Some(item) = self.current() else {
            line_label(
                c,
                r,
                &self.summary(),
                a.copy,
                FontWeight::Medium,
                p.muted,
                true,
            );
            return;
        };
        let f = self.footer(ctx);
        let art = Rect::new(f.x, r.y + s.s4, f.width, f.y - r.y - s.s4 * 2.);
        if !art.is_empty() {
            illustration(c, art, t, |c| item.draw(c, art, t));
        }
        let b = self.buttons(ctx);
        let width = if b.y >= f.bottom() {
            line_label(
                c,
                Rect::new(f.x, b.y, b.x - f.x - s.s2, b.height),
                &format!("{} of {}", self.at + 1, self.pages.len()),
                a.copy,
                FontWeight::Medium,
                p.muted,
                false,
            );
            f.width
        } else {
            b.x - f.x - s.s2
        };
        let h = a.heading + s.s1;
        line_label(
            c,
            Rect::new(f.x, f.y, width, h),
            &item.heading(),
            a.heading,
            FontWeight::SemiBold,
            p.text,
            false,
        );
        line_label(
            c,
            Rect::new(f.x, f.y + h, width, f.height - h),
            &item.detail(),
            a.copy,
            FontWeight::Regular,
            p.muted,
            false,
        );
        if self.pages.len() > 1 {
            Widget::paint(&self.nav, c, ctx);
        }
    }
    fn summary(&self) -> String {
        let Some(p) = self.current() else {
            return format!("No {} available", T::NAME);
        };
        let text = format!(
            "{}, {} of {}",
            p.description(),
            self.at + 1,
            self.pages.len()
        );
        display_text(&text).into_owned()
    }
}
impl<T: ScenePage> Widget for ScenePanel<T> {
    fn id(&self) -> WidgetId {
        self.nav.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let art = if self.pages.is_empty() {
            0.
        } else {
            let width = (c.max_width.min(t.spacing.s8 * 16.) - t.spacing.s4 * 2.).max(0.);
            t.type_scale.display * 6. + self.current().map_or(0., |p| p.extra_height(width, t))
        };
        c.constrain(Size::new(
            t.spacing.s8 * 16.,
            art + self.footer(ctx).height
                + t.spacing.s4 * 3.
                + self.extra(c.max_width.min(t.spacing.s8 * 16.), ctx),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let name = self.summary();
        let mut node = LayoutNode::new(self.id(), &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .live(LivePoliteness::Polite),
            )
            .with_contrast(ctx.theme.palette.text, ctx.theme.palette.surface, false)
            .with_contrast(ctx.theme.palette.muted, ctx.theme.palette.surface, false);
        if self.pages.len() > 1 {
            node = node.with_children(self.nav.layout(self.buttons(ctx), ctx).children);
        } else {
            self.nav.handle_event(&Event::FocusLost, ctx);
            self.nav.start();
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.bounds;
        let corners = CornerRadii::all(t.radii.xxl);
        c.fill_rounded_rect(r, corners, p.surface);
        c.stroke_rounded_rect(r, corners, t.border_width(), p.border);
        self.paint_content(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.pages.len() < 2 {
            return EventResponse::IGNORED;
        }
        if let Event::KeyDown {
            key: key @ (Key::ArrowLeft | Key::ArrowRight),
            ..
        } = e
        {
            if ctx.is_focused(self.id()) {
                self.turn(*key == Key::ArrowRight);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        let result = self.nav.handle_event(e, ctx);
        if let Some(key) = self.nav.take_action() {
            self.turn(key == "next");
        }
        result
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.pages.len() > 1 && matches!(action, AccessAction::Press | AccessAction::Focus) {
            if let Some(i) = self.nav.nodes().iter().position(|node| node.id == id) {
                self.nav.focus = if i == 0 { "back" } else { "next" }.into();
                self.nav.keyboard = true;
                if *action == AccessAction::Press {
                    self.turn(i == 1);
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
}

fn at(r: Rect, x: f32, y: f32) -> Point {
    Point::new(r.x + r.width * x, r.y + r.height * y)
}
fn time(minutes: u16) -> String {
    crate::locale::current().minutes(minutes)
}

fn illustration(c: &mut Canvas<'_>, art: Rect, t: &Theme, draw: impl FnOnce(&mut Canvas<'_>)) {
    let (p, s) = (&t.palette, t.spacing);
    c.push_clip(art);
    draw(c);
    // The canvas clip is rectangular. Mask the four outer wedges back to the surface.
    let radius = CornerRadii::all(t.radii.xxl)
        .inner(s.s4)
        .top_left
        .min(art.height.min(art.width) * 0.5);
    if radius > 0. {
        for (x, y) in [(0., 0.), (1., 0.), (0., 1.), (1., 1.)] {
            let corner = at(art, x, y);
            let mut mask = vec![corner];
            for i in 0..=12 {
                let angle = std::f32::consts::FRAC_PI_2 * i as f32 / 12.;
                mask.push(Point::new(
                    corner.x + (1. - 2. * x) * radius * (1. - angle.cos()),
                    corner.y + (1. - 2. * y) * radius * (1. - angle.sin()),
                ));
            }
            c.fill_polygon(&mask, p.surface);
        }
    }
    c.pop_clip();
}
