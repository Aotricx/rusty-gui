//! Reading a picture place by place, by mouse, touch, keys and screen reader.
use crate::{AccessAction, AccessActionKind, AccessValue, prelude::*, untrusted::display_text};

/// The place of a picture that somebody looks at. The card that owns it has the keyboard.
#[derive(Debug, Default)]
pub(super) struct Scrub {
    pub at: Option<usize>,
    held: bool,
    /// Where the picture is. Empty while there is nothing to read.
    pub area: Rect,
}
impl Scrub {
    /// Takes the picture and how many places it has, and forgets a place that is gone.
    pub fn place(&mut self, area: Rect, count: usize) {
        self.area = if count == 0 { Rect::ZERO } else { area };
        if self.area.is_empty() {
            self.held = false;
        }
        self.at = self.at.filter(|i| *i < count && !self.area.is_empty());
    }
    fn select(&mut self, at: Option<usize>) -> bool {
        let changed = self.at != at;
        self.at = at;
        changed
    }
    /// The picture as a slider. `text` says what is at the place, which is the last one until
    /// somebody looks at another.
    pub fn node(
        &self,
        id: WidgetId,
        (label, count): (&str, usize),
        text: impl Fn(usize) -> String,
        t: &Theme,
    ) -> LayoutNode {
        let last = count.saturating_sub(1);
        let at = self.at.unwrap_or(last).min(last);
        let label = display_text(label).into_owned();
        LayoutNode::new(id.derived(0), &label, WidgetRole::Control, self.area)
            .with_contrast(t.palette.muted, t.palette.surface, false)
            .with_semantics(
                Semantics::new(AccessRole::Slider)
                    .named(&label)
                    .with_actions(&[AccessActionKind::Increment, AccessActionKind::Decrement])
                    .with_value(AccessValue::Number {
                        now: at as f64,
                        min: 0.,
                        max: last as f64,
                        step: 1.,
                        text: Some(display_text(&text(at)).into_owned()),
                    }),
            )
    }
    /// The ring around the picture while the keyboard is in it.
    pub fn paint_focus(&self, c: &mut Canvas<'_>, id: WidgetId, ctx: &UiContext<'_>) {
        if ctx.is_focus_visible(id) && !self.area.is_empty() {
            let (t, r) = (ctx.theme, self.area);
            let s = t.spacing;
            let r = Rect::new(r.x - s.s0_5, r.y, r.width + s.s1, r.height);
            let corners = CornerRadii::all(t.radii.sm);
            c.draw_focus_ring(r, corners, t.focus_width, t.focus_offset, t.palette.focus);
        }
    }
    /// Handles everything but ticks. `hit` finds the place at a horizontal position.
    pub fn event(
        &mut self,
        e: &Event,
        focused: bool,
        count: usize,
        hit: impl Fn(f32) -> Option<usize>,
    ) -> EventResponse {
        let repaint = |changed: bool| EventResponse {
            needs_repaint: changed,
            ..EventResponse::IGNORED
        };
        match e {
            Event::PointerMove(pos) if !self.area.is_empty() => {
                let inside = self.held || self.area.contains_half_open(*pos);
                if !inside && focused {
                    return EventResponse::IGNORED;
                }
                let at = if inside { hit(pos.x) } else { None };
                repaint(self.select(at))
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if !self.area.contains_half_open(*pos) {
                    let changed = self.select(None);
                    return EventResponse {
                        release_focus: focused,
                        ..repaint(focused || changed)
                    };
                }
                self.held = true;
                self.select(hit(pos.x));
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp { .. } if self.held => {
                self.held = false;
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown { key, .. } if focused && !self.area.is_empty() => {
                let last = count.saturating_sub(1);
                let next = match key {
                    Key::ArrowLeft | Key::ArrowDown => {
                        Some(self.at.map_or(last, |i| i.saturating_sub(1)))
                    }
                    Key::ArrowRight | Key::ArrowUp => {
                        Some(self.at.map_or(last, |i| (i + 1).min(last)))
                    }
                    Key::Home => Some(0),
                    Key::End => Some(last),
                    Key::Escape if self.at.is_some() => None,
                    _ => return EventResponse::IGNORED,
                };
                self.select(next);
                EventResponse::HANDLED_REPAINT
            }
            Event::FocusLost => {
                self.held = false;
                repaint(self.select(None))
            }
            _ => EventResponse::IGNORED,
        }
    }
    /// A request of a screen reader.
    pub fn action(
        &mut self,
        (id, target): (WidgetId, WidgetId),
        action: &AccessAction,
        count: usize,
    ) -> EventResponse {
        if self.area.is_empty() || (target != id && target != id.derived(0)) {
            return EventResponse::IGNORED;
        }
        let last = count.saturating_sub(1);
        let at = self.at.unwrap_or(last);
        let next = match action {
            AccessAction::SetValueNumber(to) => to.clamp(0., last as f64) as usize,
            AccessAction::Increment => (at + 1).min(last),
            AccessAction::Decrement => at.saturating_sub(1),
            AccessAction::Focus => {
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            _ => return EventResponse::IGNORED,
        };
        self.select(Some(next));
        EventResponse::HANDLED_REPAINT
    }
}
