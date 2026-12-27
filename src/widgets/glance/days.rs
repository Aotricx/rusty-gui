//! A row of days to choose from, with a small picture for each.
use super::line_label;
use crate::{AccessAction, font, prelude::*, untrusted::display_text};

/// Which day is shown, and which one a person points at. The card that owns it has the keyboard.
#[derive(Debug, Default)]
pub(super) struct Days {
    pub at: usize,
    first: usize,
    hover: Option<usize>,
    pressed: Option<usize>,
    places: Vec<Rect>,
    area: Rect,
}
impl Days {
    /// Height of the row: the picture, its label and room to press.
    pub fn height(picture: f32, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let line = font::line_height(t.type_scale.meta);
        (picture + line + t.spacing.s1 * 3.).max(ctx.control_height())
    }
    /// Gives each of `count` days an equal part of `r`. An empty `r` takes the row away.
    ///
    /// Where not all are wide enough to press, those after `today` go first, as there is nothing to
    /// see yet, and then the oldest.
    pub fn place(&mut self, r: Rect, count: usize, today: usize, ctx: &UiContext<'_>) {
        self.at = self.at.min(count.saturating_sub(1));
        self.places.clear();
        self.area = r;
        self.first = 0;
        if !r.is_empty() && count > 0 {
            let sizes = ctx.theme.control_heights;
            let least = if ctx.compact { sizes.touch } else { sizes.xs };
            let fit = ((r.width / least) as usize).clamp(1, count);
            let last = (today + 1).max(fit).max(self.at + 1).min(count);
            self.first = (last - fit).min(self.at);
            let wide = r.width / fit as f32;
            let one = |i: usize| Rect::new(r.x + wide * i as f32, r.y, wide, r.height);
            self.places.extend((0..fit).map(one));
        }
    }
    pub fn is_empty(&self) -> bool {
        self.places.is_empty()
    }
    fn hit(&self, pos: Point) -> Option<usize> {
        let at = self.places.iter().position(|r| r.contains_half_open(pos));
        at.map(|i| self.first + i)
    }
    /// The choice as a screen reader sees it. `names` say the day and what is known about it.
    pub fn node(&self, id: WidgetId, label: &str, names: &[String], t: &Theme) -> LayoutNode {
        let days = self
            .places
            .iter()
            .zip(names.iter().enumerate().skip(self.first))
            .map(|(r, (i, name))| {
                let name = display_text(name).into_owned();
                LayoutNode::new(id.derived(i as u32 + 1), &name, WidgetRole::Control, *r)
                    .with_contrast(t.palette.muted, t.palette.surface, false)
                    .with_semantics(
                        Semantics::new(AccessRole::Radio)
                            .named(&name)
                            .checked(self.at == i)
                            .selected(self.at == i),
                    )
            });
        LayoutNode::new(id.derived(0), label, WidgetRole::Container, self.area)
            .with_semantics(Semantics::new(AccessRole::RadioGroup).named(label))
            .with_children(days.collect())
    }
    /// Paints the row. `picture` draws day `i` into its square.
    pub fn paint(
        &self,
        c: &mut Canvas<'_>,
        (id, ctx): (WidgetId, &UiContext<'_>),
        side: f32,
        shown: f32,
        labels: &[&str],
        mut picture: impl FnMut(&mut Canvas<'_>, usize, Rect),
    ) {
        let t = ctx.theme;
        let (s, p, size) = (t.spacing, &t.palette, t.type_scale.meta);
        let line = font::line_height(size);
        let labels = labels.iter().enumerate().skip(self.first);
        for (r, (i, label)) in self.places.iter().zip(labels) {
            let corners = CornerRadii::all(t.radii.md);
            let plate = Rect::new(r.x + s.s0_5, r.y, r.width - s.s1, r.height);
            let fill = if self.pressed == Some(i) {
                Some(p.press)
            } else if self.at == i {
                Some(p.surface_sunken)
            } else {
                (self.hover == Some(i)).then_some(p.hover)
            };
            if let Some(fill) = fill {
                c.fill_rounded_rect(plate, corners, p.surface.mix(fill, shown));
            }
            let top = r.y + (r.height - side - s.s1 - line) * 0.5;
            let square = Rect::new(r.center().x - side * 0.5, top, side, side);
            picture(c, i, square);
            let (weight, ink) = if self.at == i {
                (FontWeight::SemiBold, p.text)
            } else {
                (FontWeight::Regular, p.muted)
            };
            let row = Rect::new(r.x, square.bottom() + s.s1, r.width, line);
            line_label(c, row, label, size, weight, p.surface.mix(ink, shown), true);
            if self.at == i && ctx.is_focus_visible(id) {
                let (wide, offset) = (t.focus_width, -t.focus_width);
                c.draw_focus_ring(plate, corners, wide, offset, p.focus);
            }
        }
    }
    /// Handles the mouse, touch and keys. Returns the answer, and whether another day was chosen.
    pub fn event(&mut self, e: &Event, focused: bool) -> Option<(EventResponse, bool)> {
        if self.is_empty() {
            return None;
        }
        let repaint = |changed: bool| EventResponse {
            needs_repaint: changed,
            ..EventResponse::IGNORED
        };
        match e {
            Event::PointerMove(pos) => {
                let hover = self.hit(*pos);
                let changed = self.hover != hover;
                self.hover = hover;
                Some((repaint(changed), false))
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self.hit(*pos);
                Some(match self.pressed {
                    Some(_) => (
                        EventResponse {
                            request_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        },
                        false,
                    ),
                    None => (
                        EventResponse {
                            release_focus: focused,
                            ..repaint(focused)
                        },
                        false,
                    ),
                })
            }
            Event::PointerUp { pos, .. } if self.pressed.is_some() => {
                let chosen = self.pressed.take().filter(|i| self.hit(*pos) == Some(*i));
                let changed = chosen.is_some_and(|i| i != self.at);
                self.at = chosen.unwrap_or(self.at);
                Some((EventResponse::HANDLED_REPAINT, changed))
            }
            Event::KeyDown { key, .. } if focused => {
                let last = self.first + self.places.len() - 1;
                let next = match key {
                    Key::ArrowLeft | Key::ArrowUp => self.at.saturating_sub(1).max(self.first),
                    Key::ArrowRight | Key::ArrowDown => (self.at + 1).min(last),
                    Key::Home => self.first,
                    Key::End => last,
                    _ => return None,
                };
                let changed = next != self.at;
                self.at = next;
                Some((EventResponse::HANDLED_REPAINT, changed))
            }
            Event::FocusLost => {
                self.pressed = None;
                self.hover = None;
                Some((repaint(true), false))
            }
            _ => None,
        }
    }
    /// A request of a screen reader for one of the days. Returns whether another one was chosen.
    pub fn action(
        &mut self,
        id: WidgetId,
        target: WidgetId,
        action: &AccessAction,
    ) -> Option<(EventResponse, bool)> {
        let shown = self.first..self.first + self.places.len();
        let i = shown
            .into_iter()
            .find(|i| id.derived(*i as u32 + 1) == target)?;
        if !matches!(action, AccessAction::Press | AccessAction::Focus) {
            return None;
        }
        let changed = *action == AccessAction::Press && self.at != i;
        if changed {
            self.at = i;
        }
        let response = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        Some((response, changed))
    }
}
