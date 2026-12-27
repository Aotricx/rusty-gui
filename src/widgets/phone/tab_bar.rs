use crate::{
    AccessAction, AccessRole, Animated, Canvas, Constraints, CornerRadii, Easing, Event,
    EventResponse, FontWeight, IconName, Insets, Key, LayoutNode, MouseButton, Pace, Point, Rect,
    Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font,
    overlay::{keyboard_height, safe_area},
    widgets::{card::navigate, icon::symbol, line_label},
};

/// One of the few places an app consists of.
#[derive(Clone, Debug)]
pub struct TabBarItem {
    id: WidgetId,
    label: String,
    icon: IconName,
    badge: Option<u32>,
}
impl TabBarItem {
    /// Creates a place with its name and symbol.
    #[must_use]
    pub fn new(label: impl Into<String>, icon: IconName) -> Self {
        Self {
            id: WidgetId::next(),
            label: label.into(),
            icon,
            badge: None,
        }
    }
}

/// The places of an app at the lower edge of a phone, within reach of the thumb.
///
/// It keeps clear of what the system draws at that edge, and draws its background down to it. On a
/// tablet it stands at the side instead, see [`Self::set_upright`].
pub struct TabBar {
    id: WidgetId,
    items: Vec<TabBarItem>,
    active: usize,
    slide: Animated<f32>,
    /// Was set without a context, so the mark starts to slide with the next layout.
    moved: bool,
    pressed: Option<(usize, bool)>,
    hover: Option<usize>,
    taken: Option<usize>,
    upright: bool,
    bounds: Rect,
    inner: Rect,
}

impl TabBar {
    /// Creates a bar that shows its first place. Three to five fit a phone.
    #[must_use]
    pub fn new(items: impl IntoIterator<Item = TabBarItem>) -> Self {
        Self {
            id: WidgetId::next(),
            items: items.into_iter().collect(),
            active: 0,
            slide: Animated::new(0., Pace::Normal, Easing::EaseOutCubic),
            moved: false,
            pressed: None,
            hover: None,
            taken: None,
            upright: false,
            bounds: Rect::ZERO,
            inner: Rect::ZERO,
        }
    }
    /// Stands the places below each other, for the side of a tablet or of a phone that lies on its
    /// side. Without it they stand in a row.
    pub fn set_upright(&mut self, upright: bool) {
        self.upright = upright;
    }
    /// The place that is shown.
    #[must_use]
    pub fn selected(&self) -> usize {
        self.active
    }
    /// Shows another place, from wherever the application notices that it changed. The mark slides
    /// there after the next layout.
    pub fn set_selected(&mut self, place: usize) {
        let place = place.min(self.items.len().saturating_sub(1));
        self.moved |= place != self.active;
        self.active = place;
    }
    /// Shows another place.
    pub fn select(&mut self, place: usize, ctx: &UiContext<'_>) -> EventResponse {
        self.active = place.min(self.items.len().saturating_sub(1));
        self.slide.set_target(self.active as f32, &ctx.theme.motion);
        EventResponse {
            request_tick: self.slide.active(),
            ..EventResponse::HANDLED_REPAINT
        }
    }
    /// The place a person chose since the last call. It can be the one that is shown already, which
    /// people use to get back to its beginning.
    pub fn take_choice(&mut self) -> Option<usize> {
        self.taken.take()
    }
    /// Shows how much is new at a place. Zero takes the mark away.
    pub fn set_badge(&mut self, place: usize, count: u32) {
        if let Some(item) = self.items.get_mut(place) {
            item.badge = (count > 0).then_some(count);
        }
    }
    fn thick(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.control_heights.touch + ctx.theme.spacing.s3
    }
    fn slot(&self, i: f32, ctx: &UiContext<'_>) -> Rect {
        let n = self.items.len().max(1) as f32;
        let r = self.inner;
        if self.upright {
            let h = Self::thick(ctx) + ctx.theme.spacing.touch_gap;
            return Rect::new(r.x, r.y + i * h, r.width, h);
        }
        // On a wide window they stay together in the middle.
        let w = (r.width / n).min(ctx.theme.spacing.s8 * 5.);
        let x = r.x + (r.width - w * n) * 0.5;
        Rect::new(x + i * w, r.y, w, r.height)
    }
    fn hit(&self, p: Point, ctx: &UiContext<'_>) -> Option<usize> {
        (0..self.items.len()).find(|&i| self.slot(i as f32, ctx).contains_half_open(p))
    }
    fn choose(&mut self, i: usize, ctx: &UiContext<'_>) -> EventResponse {
        self.taken = Some(i);
        self.select(i, ctx)
    }
    /// The pill behind the symbol of the place that is shown.
    fn pill(&self, i: f32, ctx: &UiContext<'_>) -> Rect {
        let s = ctx.theme.spacing;
        let slot = self.slot(i, ctx);
        let line = font::line_height(ctx.theme.type_scale.label);
        let (w, h) = ((s.s8 * 1.75).min(slot.width), s.s6 + s.s1);
        let top = slot.y + (slot.height - h - line) * 0.5;
        Rect::new(slot.center().x - w * 0.5, top, w, h)
    }
}

impl Widget for TabBar {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.slide.active()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let safe = safe_area();
        if self.upright {
            let n = self.items.len() as f32;
            let high = n * (Self::thick(ctx) + ctx.theme.spacing.touch_gap);
            let wide = ctx.theme.spacing.s8 * 2.5 + safe.left;
            return c.constrain(Size::new(wide, high));
        }
        let high = (Self::thick(ctx) + safe.bottom - keyboard_height()).max(0.);
        c.constrain(Size::new(c.max_width, high))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let first = self.bounds == Rect::ZERO;
        self.bounds = r;
        if first {
            // An app that opens at another place does not come from the first one.
            self.slide.snap_to(self.active as f32);
            self.moved = false;
        }
        if std::mem::take(&mut self.moved) {
            self.slide.set_target(self.active as f32, &ctx.theme.motion);
        }
        let safe = safe_area();
        self.inner = r.inset(if self.upright {
            Insets {
                top: safe.top.max(ctx.theme.spacing.s2) + ctx.theme.spacing.s2,
                right: 0.,
                bottom: safe.bottom,
                left: safe.left,
            }
        } else {
            Insets {
                top: 0.,
                right: safe.right,
                bottom: safe.bottom.min(r.height),
                left: safe.left,
            }
        });
        // The keyboard slides over it. It does not move out of the way, and is not squeezed.
        let covered = !self.upright && keyboard_height() > 0.;
        if covered {
            self.inner.height = Self::thick(ctx);
        }
        let p = &ctx.theme.palette;
        let items = if covered { &[] } else { &self.items[..] };
        let nodes = items.iter().enumerate().map(|(i, item)| {
            let slot = self.slot(i as f32, ctx);
            let on = i == self.active;
            let ink = if on { p.text } else { p.muted };
            let mut semantics = Semantics::new(AccessRole::Tab)
                .named(&item.label)
                .selected(on);
            if let Some(n) = item.badge {
                semantics = semantics.described(format!("{n} new"));
            }
            LayoutNode::new(item.id, &item.label, WidgetRole::Control, slot)
                .with_contrast(ink, p.surface, false)
                .with_semantics(semantics)
        });
        LayoutNode::new(self.id, "TabBar", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::TabList).named("Places"))
            .with_children(nodes.collect())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let (b, line) = (self.bounds, t.border_width());
        if b.is_empty() {
            return;
        }
        c.push_clip(b);
        c.fill_rect(b, p.surface);
        let edge = if self.upright {
            Rect::new(b.right() - line, b.y, line, b.height)
        } else {
            Rect::new(b.x, b.y, b.width, line)
        };
        c.fill_rect(edge, p.border);
        if self.items.is_empty() {
            c.pop_clip();
            return;
        }
        let round = CornerRadii::all(t.radii.pill);
        let under = self.pill(self.slide.value(), ctx);
        c.fill_rounded_rect(under, round, p.selected);
        for (i, item) in self.items.iter().enumerate() {
            let pill = self.pill(i as f32, ctx);
            let slot = self.slot(i as f32, ctx);
            let on = i == self.active;
            let down = self.pressed == Some((i, true));
            if down || (self.hover == Some(i) && !on) {
                c.fill_rounded_rect(pill, round, if down { p.press } else { p.hover });
            }
            if on && ctx.is_focus_visible(self.id) {
                c.draw_focus_ring(pill, round, t.focus_width, -t.focus_width, p.focus);
            }
            let ink = if on { p.text } else { p.muted };
            let side = s.s5;
            let center = pill.center();
            let icon = Rect::new(center.x - side * 0.5, center.y - side * 0.5, side, side);
            symbol(c, icon, item.icon, ink, ctx);
            let words = Rect::new(
                slot.x,
                pill.bottom(),
                slot.width,
                font::line_height(t.type_scale.label),
            );
            let weight = if on {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            };
            line_label(c, words, &item.label, t.type_scale.label, weight, ink, true);
            if let Some(n) = item.badge {
                let text = if n > 99 { "99+".into() } else { n.to_string() };
                let size = t.type_scale.label;
                let h = font::line_height(size);
                let w = font::measure_text(&text, size, FontWeight::SemiBold).width + s.s2;
                let mark = Rect::new(center.x + s.s1, pill.y - s.s0_5, w.max(h), h);
                c.fill_rounded_rect(mark, round, p.accent);
                line_label(
                    c,
                    mark,
                    &text,
                    size,
                    FontWeight::SemiBold,
                    p.accent_text,
                    true,
                );
            }
        }
        c.pop_clip();
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let found = self.items.iter().position(|i| i.id == target);
        match (found, action) {
            (Some(i), AccessAction::Press) => self.choose(i, ctx),
            (Some(_), AccessAction::Focus) => EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            },
            _ => crate::widget::keyboard_action(self, target, action, ctx),
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = match *e {
            Event::Tick { dt_ms } => {
                let moved = self.slide.active();
                self.slide.advance(dt_ms, &ctx.theme.motion);
                EventResponse {
                    needs_repaint: moved,
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => match self.hit(pos, ctx) {
                Some(i) => {
                    self.pressed = Some((i, true));
                    EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    }
                }
                None => EventResponse {
                    handled: self.bounds.contains_half_open(pos),
                    ..EventResponse::IGNORED
                },
            },
            Event::PointerMove(pos) => {
                let over = self.hit(pos, ctx);
                let before = (self.hover, self.pressed);
                self.hover = over;
                if let Some((i, inside)) = &mut self.pressed {
                    *inside = over == Some(*i);
                }
                EventResponse {
                    handled: self.pressed.is_some(),
                    needs_repaint: before != (self.hover, self.pressed),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerUp { pos, .. } => match self.pressed.take() {
                Some((i, _)) if self.hit(pos, ctx) == Some(i) => self.choose(i, ctx),
                Some(_) => EventResponse::HANDLED_REPAINT,
                None => EventResponse::IGNORED,
            },
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => match key {
                Key::ArrowLeft
                | Key::ArrowRight
                | Key::ArrowUp
                | Key::ArrowDown
                | Key::Home
                | Key::End => {
                    let to = navigate(Some(self.active), self.items.len(), key, |_| true);
                    let response = self.choose(to.unwrap_or(self.active), ctx);
                    // The keyboard never waits for a movement.
                    self.slide.snap_to(self.active as f32);
                    response
                }
                Key::Enter | Key::Character(' ') => self.choose(self.active, ctx),
                _ => EventResponse::IGNORED,
            },
            Event::FocusLost => {
                let shown = self.pressed.take().is_some() | self.hover.take().is_some();
                EventResponse {
                    needs_repaint: shown,
                    ..EventResponse::IGNORED
                }
            }
            _ => EventResponse::IGNORED,
        };
        response.request_tick = self.slide.active();
        response
    }
}
