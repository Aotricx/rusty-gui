//! Two pictures in one frame, with a line to pull across.
use super::Glide;
use crate::widgets::{Control, icon::draw_icon, label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, ContentFit, CornerRadii,
    Event, EventResponse, FontWeight, IconName, Key, LayoutNode, MouseButton, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole, accessibility::AccessValue, font,
    input::CursorIcon, scene::ImageData,
};
use std::sync::Arc;

/// Shows two pictures of the same thing in one frame: left of a line the first, right of it the
/// second. Pull the line, press anywhere, or use the arrow keys.
///
/// Both pictures fill the frame, which has the shape of the first one.
///
/// ```
/// use rusty_gui::{CompareSlider, scene::ImageData};
/// use std::sync::Arc;
/// if let (Some(raw), Some(edited)) = (
///     ImageData::new(1, 1, vec![90, 90, 90, 255]),
///     ImageData::new(1, 1, vec![240, 160, 80, 255]),
/// ) {
///     let compare = CompareSlider::new(Arc::new(raw), Arc::new(edited))
///         .with_labels("Raw", "Edited");
///     assert_eq!(compare.position(), 0.5);
/// }
/// ```
#[derive(Debug)]
pub struct CompareSlider {
    control: Control,
    pictures: [Arc<ImageData>; 2],
    labels: [String; 2],
    line: Glide,
    dragging: bool,
}
impl CompareSlider {
    /// Compares two pictures, `before` on the left.
    #[must_use]
    pub fn new(before: Arc<ImageData>, after: Arc<ImageData>) -> Self {
        Self {
            control: Control::new(),
            pictures: [before, after],
            labels: ["Before".into(), "After".into()],
            line: Glide::new(0.5),
            dragging: false,
        }
    }
    /// What the two pictures are called.
    #[must_use]
    pub fn with_labels(mut self, before: impl Into<String>, after: impl Into<String>) -> Self {
        self.labels = [before.into(), after.into()];
        self
    }
    /// Replaces the right-hand image without resetting the divider or keyboard focus.
    pub fn set_after(&mut self, image: Arc<ImageData>, label: impl Into<String>) {
        self.pictures[1] = image;
        self.labels[1] = label.into();
    }
    /// Where the line is, from zero at the left to one at the right.
    #[must_use]
    pub fn position(&self) -> f32 {
        self.line.to
    }
    /// Moves the line.
    pub fn set_position(&mut self, position: f32) {
        if position.is_finite() {
            self.line.to = position.clamp(0., 1.);
        }
    }
    fn part(&self, x: f32) -> f32 {
        let r = self.control.bounds;
        ((x - r.x) / r.width.max(1.)).clamp(0., 1.)
    }
    fn chip(&self, i: usize, ctx: &UiContext<'_>) -> Rect {
        let s = ctx.theme.spacing;
        let size = ctx.theme.type_scale.label;
        let text = font::measure_text(&self.labels[i], size, FontWeight::Medium).width;
        let (wide, high) = (text.ceil() + s.s2 * 2., font::line_height(size) + s.s1);
        let r = self.control.bounds;
        let x = if i == 0 {
            r.x + s.s3
        } else {
            r.right() - s.s3 - wide
        };
        Rect::new(x, r.y + s.s3, wide, high)
    }
}
impl Widget for CompareSlider {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn wants_tick(&self) -> bool {
        self.line.moving()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        let data = &self.pictures[0];
        let (w, h) = (data.width() as f32, data.height() as f32);
        if w <= 0. || h <= 0. {
            return c.constrain(Size::ZERO);
        }
        let wide = w.min(c.max_width);
        let high = (wide * h / w).min(c.max_height);
        c.constrain(Size::new((high * w / h).min(wide), high))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        if ctx.theme.motion.reduced || !crate::overlay::is_visible(r) {
            self.line.at = self.line.to;
        }
        let p = &ctx.theme.palette;
        let percent = f64::from((self.line.to * 100.).round());
        let [before, after] = &self.labels;
        LayoutNode::new(self.id(), "CompareSlider", WidgetRole::Control, r)
            .with_interactive(!self.control.disabled)
            .with_contrast(p.text, p.surface_overlay, false)
            .with_semantics(
                Semantics::new(AccessRole::Slider)
                    .named(format!("{before} and {after}"))
                    .with_value(AccessValue::Number {
                        now: percent,
                        min: 0.,
                        max: 100.,
                        step: 5.,
                        text: Some(format!("{percent} percent {before}")),
                    })
                    .disabled(self.control.disabled)
                    .with_actions(&[
                        AccessActionKind::Focus,
                        AccessActionKind::Increment,
                        AccessActionKind::Decrement,
                        AccessActionKind::SetValue,
                    ]),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let r = self.control.bounds;
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let round = CornerRadii::all(t.radii.lg);
        c.fill_rounded_rect(r, round, p.surface_sunken);
        let scale = c.scale_factor();
        let x = r.x + ((r.width * self.line.at) * scale).round() / scale;
        let sides = [
            Rect::new(r.x, r.y, x - r.x, r.height),
            Rect::new(x, r.y, r.right() - x, r.height),
        ];
        for (i, side) in sides.into_iter().enumerate() {
            let data = &self.pictures[i];
            if side.width <= 0. || data.is_empty() {
                continue;
            }
            let size = Size::new(data.width() as f32, data.height() as f32);
            // Only the outer corners are round. Near the edge the other side has them as well.
            let near = |left: f32| (round.top_left - left).max(0.);
            let radii = if i == 0 {
                CornerRadii {
                    top_right: near(r.right() - x),
                    bottom_right: near(r.right() - x),
                    ..round
                }
            } else {
                CornerRadii {
                    top_left: near(x - r.x),
                    bottom_left: near(x - r.x),
                    ..round
                }
            };
            c.draw_shared_image(data, ContentFit::Cover.bounds(size, r), side, radii, 1.);
        }
        c.stroke_rounded_rect(r, round, t.border_width(), p.border);
        for i in 0..2 {
            // A label makes room when the line comes.
            let place = self.chip(i, ctx);
            let free = if i == 0 {
                x - place.right()
            } else {
                place.x - x
            };
            let alpha = ((free - s.s1) / s.s3).clamp(0., 1.);
            if alpha > 0. && !self.labels[i].is_empty() {
                let pill = CornerRadii::all(place.height * 0.5);
                c.fill_rounded_rect(place, pill, p.surface_overlay.with_alpha(alpha));
                let ink = p.text.with_alpha(alpha);
                label(c, place, &self.labels[i], t.type_scale.label, ink, true);
            }
        }
        // The line and its handle, in one tone on every picture.
        let wide = s.s0_5;
        let line = Rect::new(x - wide * 0.5, r.y, wide, r.height);
        c.fill_rounded_rect(line, CornerRadii::ZERO, p.surface_overlay);
        let half = if ctx.compact { s.s5 } else { s.s4 };
        let x = x.clamp(r.x + half, (r.right() - half).max(r.x + half));
        let knob = Rect::new(x - half, r.center().y - half, half * 2., half * 2.);
        let pill = CornerRadii::all(half);
        c.draw_elevation_shadow(knob, pill, 2, t.mode);
        c.fill_rounded_rect(knob, pill, p.surface_overlay);
        let (edge, ink) = if self.dragging {
            (t.focus_width, p.accent)
        } else {
            (t.border_width(), p.control_border(self.control.hovered))
        };
        c.stroke_rounded_rect(knob, pill, edge, ink);
        let side = s.s4;
        let y = knob.center().y - side * 0.5;
        for (icon, left) in [
            (IconName::ChevronLeft, x - side * 0.9),
            (IconName::ChevronRight, x - side * 0.1),
        ] {
            let place = Rect::new(left, y, side, side);
            draw_icon(c, place, icon, t.focus_width, p.text);
        }
        if ctx.is_focus_visible(self.id()) {
            c.draw_focus_ring(knob, pill, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let (AccessAction::SetValueNumber(to), true) = (action, target == self.id()) {
            self.set_position((*to / 100.) as f32);
            if ctx.theme.motion.reduced {
                self.line.at = self.line.to;
            }
            return EventResponse {
                request_tick: self.line.moving(),
                ..EventResponse::HANDLED_REPAINT
            };
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.control.disabled {
            return EventResponse::IGNORED;
        }
        let (r, _) = self.control.handle(e, ctx);
        let going = EventResponse {
            request_tick: !ctx.theme.motion.reduced,
            ..EventResponse::HANDLED_REPAINT
        };
        match e {
            Event::Tick { dt_ms } => {
                let near = 0.25 / self.control.bounds.width.max(1.);
                let moved = self.line.step(*dt_ms, near, ctx.theme.motion.reduced);
                EventResponse {
                    needs_repaint: moved,
                    request_tick: self.line.moving(),
                    ..r
                }
            }
            Event::PointerMove(pos) if self.dragging => {
                // The line is under the finger, not on its way to it.
                self.line = Glide::new(self.part(pos.x));
                EventResponse {
                    cursor: Some(CursorIcon::ResizeEW),
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerMove(_) => EventResponse {
                cursor: self.control.hovered.then_some(CursorIcon::ResizeEW),
                ..r
            },
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.control.bounds.contains_half_open(*pos) => {
                self.dragging = true;
                self.set_position(self.part(pos.x));
                if ctx.theme.motion.reduced {
                    self.line.at = self.line.to;
                }
                r.merge(going)
            }
            Event::PointerUp { .. } if self.dragging => {
                self.dragging = false;
                r.merge(EventResponse::HANDLED_REPAINT)
            }
            Event::FocusLost => {
                self.dragging = false;
                r
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let now = self.line.to;
                let to = match key {
                    Key::ArrowRight | Key::ArrowUp => now + 0.05,
                    Key::ArrowLeft | Key::ArrowDown => now - 0.05,
                    Key::PageUp => now + 0.25,
                    Key::PageDown => now - 0.25,
                    Key::Home => 0.,
                    Key::End => 1.,
                    _ => return r,
                };
                self.line = Glide::new(to.clamp(0., 1.));
                EventResponse::HANDLED_REPAINT
            }
            _ => r,
        }
    }
}
impl CompareSlider {
    control_accessors!();
}
