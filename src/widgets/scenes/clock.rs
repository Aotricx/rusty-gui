use super::*;
use crate::civil::{CivilDateTime, TimeZone, format_utc_offset};
use std::f32::consts::TAU;

/// Analogue and digital local clocks for comparing places.
pub struct WorldClock {
    control: crate::widgets::Control,
    clocks: Vec<LocalClock>,
    rows: Vec<(WidgetId, Rect)>,
    at: usize,
    changed: Option<usize>,
    pressed: Option<usize>,
    hover: Option<usize>,
}

/// A city at an instant, with its offset at that instant.
#[derive(Clone, Debug)]
pub struct LocalClock {
    place: String,
    local: CivilDateTime,
    offset: i32,
    zone: TimeZone,
    window: (u16, u16),
}
impl LocalClock {
    /// Resolves the time zone, including any daylight saving change, at Unix seconds.
    pub fn new(place: impl Into<String>, zone: &TimeZone, unix_seconds: i64) -> Self {
        Self {
            place: place.into(),
            local: zone.civil(unix_seconds),
            offset: zone.offset_at(unix_seconds),
            zone: zone.clone(),
            window: (540, 1200),
        }
    }
    /// Chooses local calling hours, in minutes from midnight. Defaults to 09:00–20:00.
    #[must_use]
    pub fn with_call_window(mut self, start: u16, end: u16) -> Self {
        self.window = (start % 1440, end.min(1440));
        self
    }
    /// True during the configured interval, which may cross midnight.
    pub fn can_call(&self) -> bool {
        let (start, end) = self.window;
        let now = u16::from(self.local.hour) * 60 + u16::from(self.local.minute);
        if start <= end {
            (start..end).contains(&now)
        } else {
            now >= start || now < end
        }
    }
    fn status(&self) -> String {
        format!(
            "{}   ·   {}",
            if (6..18).contains(&self.local.hour) {
                "Day"
            } else {
                "Night"
            },
            if self.can_call() {
                "Call hours"
            } else {
                "Quiet hours"
            }
        )
    }
    /// The name of the place.
    #[must_use]
    pub fn place(&self) -> &str {
        &self.place
    }
    /// The same place and calling hours at another moment.
    pub(crate) fn at(&self, unix_seconds: i64) -> Self {
        Self::new(self.place.clone(), &self.zone, unix_seconds)
            .with_call_window(self.window.0, self.window.1)
    }
    /// The local calendar date and time.
    pub fn local(&self) -> CivilDateTime {
        self.local
    }
}
impl ScenePage for LocalClock {
    const NAME: &'static str = "clock";
    fn heading(&self) -> String {
        format!(
            "{}   {}",
            crate::locale::current().clock(self.local),
            self.place
        )
    }
    fn detail(&self) -> String {
        format!(
            "{}  ·  UTC{}",
            crate::locale::current().month_day(self.local),
            format_utc_offset(self.offset)
        )
    }
    fn description(&self) -> String {
        format!("{}, {}, {}", self.heading(), self.detail(), self.status())
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let night = !(6..18).contains(&self.local.hour);
        let ink = if night {
            data_color(t, 6)
        } else {
            data_color(t, 1)
        };
        let radius = r.height.min(r.width) * 0.49;
        let center = r.center();
        let polar = |turn: f32, scale: f32| {
            Point::new(
                center.x + radius * scale * (turn * TAU).sin(),
                center.y - radius * scale * (turn * TAU).cos(),
            )
        };
        // Long hour strokes stand out from the finer minute divisions.
        c.fill_circle(center, radius, p.surface.mix(ink, 0.18));
        c.fill_circle(center, radius * 0.94, p.surface);
        for i in 0..60 {
            let major = i % 5 == 0;
            let angle = i as f32 / 60.;
            c.draw_line(
                polar(angle, 0.87),
                polar(angle, if major { 0.75 } else { 0.84 }),
                if major {
                    t.focus_width
                } else {
                    t.border_width()
                },
                if major { p.text } else { p.muted },
            );
        }
        let minute = f32::from(self.local.minute) / 60.;
        let hour = (f32::from(self.local.hour % 12) + minute) / 12.;
        c.draw_line(polar(hour, -0.1), polar(hour, 0.49), t.spacing.s1_5, p.text);
        c.draw_line(polar(minute, -0.14), polar(minute, 0.72), t.spacing.s1, ink);
        c.fill_circle(center, t.spacing.s1_5, p.text);
        c.fill_circle(center, t.spacing.s0_5, p.surface);
    }
}

impl WorldClock {
    /// Displays every supplied city at once, in order.
    pub fn new(clocks: impl IntoIterator<Item = LocalClock>) -> Self {
        let mut result = Self {
            control: crate::widgets::Control::new(),
            clocks: vec![],
            rows: vec![],
            at: 0,
            changed: None,
            pressed: None,
            hover: None,
        };
        result.set_pages(clocks);
        result
    }
    /// Replaces the list of places.
    pub fn set_pages(&mut self, clocks: impl IntoIterator<Item = LocalClock>) {
        self.clocks = clocks.into_iter().collect();
        self.rows = (0..self.clocks.len())
            .map(|_| (WidgetId::next(), Rect::ZERO))
            .collect();
        self.select(self.at);
        self.pressed = None;
        self.hover = None;
    }
    /// Updates every local clock at the same Unix second.
    pub fn set_instant(&mut self, unix_seconds: i64) {
        for clock in &mut self.clocks {
            clock.local = clock.zone.civil(unix_seconds);
            clock.offset = clock.zone.offset_at(unix_seconds);
        }
    }
    /// Selects one place by index.
    pub fn select(&mut self, i: usize) {
        self.at = i.min(self.rows.len().saturating_sub(1));
        self.changed = None;
    }
    /// The selected place, if any.
    pub fn current(&self) -> Option<&LocalClock> {
        self.clocks.get(self.at)
    }
    /// Consumes a user selection.
    pub fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }
    fn stacked(t: &Theme, width: f32) -> bool {
        width < t.type_scale.copy * 19.
    }
    fn row_height(t: &Theme, width: f32) -> f32 {
        if Self::stacked(t, width) {
            return 5. * crate::font::line_height(t.type_scale.copy_lg) + t.spacing.s6;
        }
        t.type_scale.heading + t.type_scale.copy * 2. + t.spacing.s8 + t.spacing.s4
    }
    fn hit(&self, pos: Point) -> Option<usize> {
        self.rows
            .iter()
            .position(|(_, r)| r.contains_half_open(pos))
    }
    fn choose(&mut self, i: usize) {
        if i != self.at && i < self.rows.len() {
            self.at = i;
            self.changed = Some(i);
        }
    }
}
impl Widget for WorldClock {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let n = self.rows.len().max(1) as f32;
        c.constrain(Size::new(
            t.spacing.s8 * 16.,
            Self::row_height(t, c.max_width) * n + t.spacing.touch_gap * (n - 1.),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        let title = if self.rows.is_empty() {
            "No clocks"
        } else {
            "World clocks"
        };
        let mut node = LayoutNode::new(self.id(), title, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(title));
        let gap = ctx.theme.spacing.touch_gap;
        let height = Self::row_height(ctx.theme, r.width)
            .min(((r.height + gap) / self.rows.len().max(1) as f32 - gap).max(0.));
        for (i, ((id, row), clock)) in self.rows.iter_mut().zip(&self.clocks).enumerate() {
            *row = Rect::new(r.x, r.y + i as f32 * (height + gap), r.width, height);
            let name = clock.description();
            let name = display_text(&name);
            node.children.push(
                LayoutNode::new(*id, name.as_ref(), WidgetRole::Control, *row)
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(name.as_ref())
                            .pressed(i == self.at),
                    )
                    .with_contrast(ctx.theme.palette.text, ctx.theme.palette.surface, false),
            );
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        if self.rows.is_empty() {
            line_label(
                c,
                self.control.bounds,
                "No clocks",
                a.copy,
                FontWeight::Medium,
                p.muted,
                true,
            );
        }
        for (i, ((_, row), clock)) in self.rows.iter().zip(&self.clocks).enumerate() {
            let corners = CornerRadii::all(t.radii.xl);
            let fill = if self.pressed == Some(i) {
                p.press
            } else if self.hover == Some(i) {
                p.hover
            } else {
                p.surface
            };
            c.fill_rounded_rect(*row, corners, fill);
            c.stroke_rounded_rect(
                *row,
                corners,
                if i == self.at {
                    t.focus_width
                } else {
                    t.border_width()
                },
                if i == self.at { p.accent_ink } else { p.border },
            );
            if i == self.at && ctx.is_focus_visible(self.id()) {
                c.draw_focus_ring(*row, corners, t.focus_width, t.focus_offset, p.focus);
            }
            let body = row.inset(Insets::all(s.s3));
            if Self::stacked(t, row.width) {
                let h = body.height / 5.;
                let side = (h * 2.).min(body.width * 0.28);
                let dial = Rect::new(body.x, body.y + h - side * 0.5, side, side);
                c.push_clip(*row);
                clock.draw(c, dial, t);
                let locale = crate::locale::current();
                let lines = [
                    (
                        locale.clock(clock.local),
                        a.copy,
                        FontWeight::SemiBold,
                        p.text,
                    ),
                    (
                        locale.month_day(clock.local),
                        a.copy,
                        FontWeight::Regular,
                        p.muted,
                    ),
                    (clock.place.clone(), a.copy_lg, FontWeight::SemiBold, p.text),
                    (
                        format!("UTC{}", format_utc_offset(clock.offset)),
                        a.copy,
                        FontWeight::Regular,
                        p.muted,
                    ),
                    (clock.status(), a.label, FontWeight::Medium, p.text),
                ];
                for (j, (text, size, weight, ink)) in lines.into_iter().enumerate() {
                    let x = if j < 2 { dial.right() + s.s3 } else { body.x };
                    let line = Rect::new(x, body.y + j as f32 * h, body.right() - x, h);
                    line_label(c, line, &text, size, weight, ink, false);
                }
                c.pop_clip();
                continue;
            }
            let side = body.height.min(body.width * 0.28);
            let dial = Rect::new(body.x, body.center().y - side * 0.5, side, side);
            c.push_clip(*row);
            clock.draw(c, dial, t);
            let x = dial.right() + s.s3;
            let width = body.right() - x;
            let compact = width < a.heading * 13.;
            let h = body.height / 3.;
            let size = if compact { a.copy_lg } else { a.heading };
            line_label(
                c,
                Rect::new(x, body.y, width, h),
                &clock.heading(),
                size,
                FontWeight::SemiBold,
                p.text,
                false,
            );
            line_label(
                c,
                Rect::new(x, body.y + h, width, h),
                &clock.detail(),
                a.copy,
                FontWeight::Regular,
                p.muted,
                false,
            );
            line_label(
                c,
                Rect::new(x, body.y + h * 2., width, h),
                &clock.status(),
                a.copy,
                FontWeight::Medium,
                p.text,
                false,
            );
            c.pop_clip();
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.rows.is_empty() {
            return EventResponse::IGNORED;
        }
        match *e {
            Event::KeyDown { key: Key::Tab, .. } if ctx.focused.is_none() => {
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let i = match key {
                    Key::Home => 0,
                    Key::End => self.rows.len() - 1,
                    Key::ArrowUp => self.at.saturating_sub(1),
                    Key::ArrowDown => self.at + 1,
                    _ => return EventResponse::IGNORED,
                };
                self.choose(i);
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self.hit(pos);
                if self.pressed.is_none() {
                    return EventResponse::IGNORED;
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerMove(pos) => {
                let hit = self.hit(pos);
                let changes = self.hover != hit;
                self.hover = hit;
                return EventResponse {
                    needs_repaint: changes,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let Some(i) = self.pressed.take() else {
                    return EventResponse::IGNORED;
                };
                if self.hit(pos) == Some(i) {
                    self.choose(i);
                }
            }
            Event::FocusLost => {
                self.hover = None;
                self.pressed = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = self.rows.iter().position(|(key, _)| id == *key) {
            if matches!(action, AccessAction::Press | AccessAction::Focus) {
                self.choose(i);
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
}
