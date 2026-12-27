use super::*;
use crate::widgets::draw_icon;
use std::collections::{HashMap, HashSet};

/// Seat selection for a two-by-two train or coach with a central aisle.
/// Availability comes from the app. Changes are requests, never reservations.
pub struct SeatPicker {
    id: WidgetId,
    coach: String,
    seats: Vec<String>,
    taken: HashSet<String>,
    details: HashMap<String, String>,
    pair: Button,
    pair_focus: bool,
    party: usize,
    selected: Vec<String>,
    changed: bool,
    cursor: Option<usize>,
    hover: Option<usize>,
    pressed: Option<usize>,
    bounds: Rect,
    cells: Vec<Rect>,
}
impl SeatPicker {
    /// Give each row four unique labels from left to right. Empty strings leave gaps.
    pub fn new(
        coach: impl Into<String>,
        rows: impl IntoIterator<Item = [impl Into<String>; 4]>,
    ) -> Self {
        let mut seen = HashSet::new();
        let seats: Vec<String> = rows
            .into_iter()
            .flatten()
            .map(|label| {
                let label = label.into();
                if seen.insert(label.clone()) {
                    label
                } else {
                    String::new()
                }
            })
            .collect();
        Self {
            id: WidgetId::next(),
            coach: coach.into(),
            cursor: seats.iter().position(|s| !s.is_empty()),
            seats,
            taken: HashSet::new(),
            details: HashMap::new(),
            pair: Button::new("Best 2 together").with_round(true),
            pair_focus: false,
            party: 1,
            selected: Vec::new(),
            changed: false,
            hover: None,
            pressed: None,
            bounds: Rect::ZERO,
            cells: Vec::new(),
        }
    }
    /// Supplies an optional short fare or class per label. Long text is
    /// shortened on the cushion but read in full by assistive technology.
    #[must_use]
    pub fn with_details(
        mut self,
        details: impl IntoIterator<Item = (impl Into<String>, impl Into<String>)>,
    ) -> Self {
        self.details = details
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .filter(|(_, v)| !v.is_empty())
            .collect();
        self
    }
    /// Number of passengers, at least one. A lone passenger can switch in one press.
    #[must_use]
    pub fn with_party_size(mut self, count: usize) -> Self {
        self.party = count.max(1);
        self.selected.truncate(self.party);
        self
    }
    /// Replaces the unavailable labels. If someone took a chosen seat the app receives
    /// the remaining choices through [Self::take_changed].
    pub fn set_taken(&mut self, labels: impl IntoIterator<Item = impl Into<String>>) {
        self.taken = labels.into_iter().map(Into::into).collect();
        let old = self.selected.len();
        self.selected.retain(|s| !self.taken.contains(s));
        self.changed |= old != self.selected.len();
        self.pressed = None;
        self.hover = None;
        if !self.cursor.is_some_and(|i| self.free(i)) {
            self.cursor = (0..self.seats.len()).find(|&i| self.free(i));
        }
    }
    /// Restores valid, available seat labels in order, without reporting a change.
    pub fn select(&mut self, labels: impl IntoIterator<Item = impl AsRef<str>>) {
        self.selected.clear();
        for label in labels {
            if self.selected.len() == self.party {
                break;
            }
            if let Some(i) = self.seats.iter().position(|s| s == label.as_ref()) {
                if self.free(i) && !self.selected.contains(&self.seats[i]) {
                    self.selected.push(self.seats[i].clone());
                    self.cursor = Some(i);
                }
            }
        }
        self.changed = false;
    }
    /// Seat labels in passenger order.
    pub fn selected(&self) -> &[String] {
        &self.selected
    }
    /// Latest selection after a toggle or loss of a seat, once.
    pub fn take_changed(&mut self) -> Option<Vec<String>> {
        std::mem::take(&mut self.changed).then(|| self.selected.clone())
    }
    fn free(&self, i: usize) -> bool {
        self.seats
            .get(i)
            .is_some_and(|s| !s.is_empty() && !self.taken.contains(s))
    }
    fn toggle(&mut self, i: usize) {
        let name = &self.seats[i];
        if let Some(old) = self.selected.iter().position(|s| s == name) {
            self.selected.remove(old);
        } else {
            if self.party == 1 {
                self.selected.clear();
            }
            if self.selected.len() == self.party {
                return;
            }
            self.selected.push(name.clone());
        }
        self.changed = true;
    }
    // Each pair occupies one side of the aisle. Prefer keeping a passenger
    // in place, then use coach order. Never infer a price from display text.
    fn best_pair(&self) -> Option<[usize; 2]> {
        for (passenger, label) in self.selected.iter().enumerate() {
            let i = self.seats.iter().position(|s| s == label)?;
            let neighbor = i ^ 1;
            if self.free(neighbor) {
                return Some(if passenger == 0 {
                    [i, neighbor]
                } else {
                    [neighbor, i]
                });
            }
        }
        (0..self.seats.len())
            .step_by(2)
            .find(|&i| self.free(i) && self.free(i + 1))
            .map(|i| [i, i + 1])
    }
    fn pair_context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: (self.pair_focus && ctx.is_focused(self.id)).then_some(self.pair.id()),
            ..*ctx
        }
    }
    fn pair_response(&mut self, response: EventResponse) -> EventResponse {
        if response.request_focus {
            self.pair_focus = true;
            self.pressed = None;
        }
        if self.pair.was_clicked() {
            if let Some(pair) = self.best_pair() {
                let labels = pair.map(|i| self.seats[i].clone());
                if self.selected != labels {
                    self.selected = Vec::from(labels);
                    self.cursor = Some(pair[0]);
                    self.changed = true;
                }
            }
        }
        response
    }
    fn caption(&self) -> String {
        let count = self.selected.len();
        if self.cursor.is_none() {
            return "No seats available".into();
        }
        if count == 0 {
            return if self.party == 1 {
                "Choose a seat".into()
            } else {
                format!("Choose {} seats", self.party)
            };
        }
        format!("{count} of {}  ·  {}", self.party, self.selected.join(", "))
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.cells
            .iter()
            .position(|r| r.contains_half_open(p))
            .filter(|&i| self.free(i))
    }
    fn step(&self, t: &Theme) -> f32 {
        t.control_heights.touch
            + t.spacing.touch_gap
            + if self.details.is_empty() {
                0.
            } else {
                t.type_scale.label + t.spacing.s1
            }
    }
    fn header(t: &Theme) -> f32 {
        t.type_scale.heading + t.type_scale.copy + t.spacing.s8 + t.spacing.s2
    }
    fn room(&self, t: &Theme) -> f32 {
        (self.seats.len() / 4) as f32 * self.step(t)
    }
    fn seat_name(&self, i: usize) -> String {
        let place = if matches!(i % 4, 0 | 3) {
            "window"
        } else {
            "aisle"
        };
        format!(
            "{}, {place}{}{}",
            display_text(&self.seats[i]),
            self.details
                .get(&self.seats[i])
                .map(|d| format!(", {}", display_text(d)))
                .unwrap_or_default(),
            if self.free(i) { "" } else { ", taken" }
        )
    }
}
impl Widget for SeatPicker {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        c.constrain(Size::new(
            t.spacing.s8 * 14.,
            Self::header(t)
                + self.room(t)
                + t.spacing.s8
                + t.spacing.s4
                + if self.party == 2 && !self.seats.is_empty() {
                    ctx.control_height() + t.spacing.s2
                } else {
                    0.
                },
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let s = t.spacing;
        let gap = s.touch_gap;
        let w = ((r.width - s.s3 * 4. - s.s8 - gap * 2.) * 0.25)
            .max(t.control_heights.touch)
            .min((s.s8 * 2.).max(t.control_heights.touch));
        let aisle = (r.width - 4. * w - 2. * gap - s.s3 * 4.).clamp(gap, s.s8 * 2.);
        let mid = r.center().x;
        let first = mid - aisle * 0.5 - 2. * w - gap;
        let label = format!("{}, {}", self.coach, self.caption());
        let mut node = LayoutNode::new(self.id, &label, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(display_text(&label).as_ref())
                    .live(LivePoliteness::Polite),
            )
            .with_contrast(t.palette.muted, t.palette.surface, false)
            .with_contrast(t.palette.text, t.palette.surface, false)
            .with_contrast(t.palette.accent_text, t.palette.accent, false);
        self.cells.clear();
        for i in 0..self.seats.len() {
            let col = i % 4;
            let x = first
                + (col % 2) as f32 * (w + gap)
                + if col < 2 { 0. } else { 2. * w + gap + aisle };
            let y = r.y + Self::header(t) + (i / 4) as f32 * self.step(t);
            let rect = Rect::new(x, y, w, self.step(t) - gap);
            self.cells.push(rect);
            if self.seats[i].is_empty() {
                continue;
            }
            let name = self.seat_name(i);
            node.children.push(
                LayoutNode::new(self.id.derived(i as u32), &name, WidgetRole::Control, rect)
                    .with_interactive(self.free(i))
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(&name)
                            .pressed(self.selected.contains(&self.seats[i]))
                            .disabled(!self.free(i)),
                    ),
            );
        }
        if self.party == 2 && !self.cells.is_empty() {
            self.pair.set_disabled(self.best_pair().is_none());
            self.pair_focus &= !self.pair.is_disabled();
            let size = self.pair.measure(Constraints::loose(r.size()), ctx);
            let area = Rect::new(
                mid - size.width * 0.5,
                r.y + Self::header(t) + self.room(t) + s.s8 + s.s2,
                size.width,
                size.height,
            );
            node.children
                .push(self.pair.layout(area, &self.pair_context(ctx)));
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a, p) = (t.spacing, t.type_scale, &t.palette);
        let r = self.bounds;
        let corners = CornerRadii::all(t.radii.xxl);
        c.fill_rounded_rect(r, corners, p.surface);
        c.stroke_rounded_rect(r, corners, t.border_width(), p.border);
        let title = Rect::new(
            r.x + s.s4,
            r.y + s.s3,
            r.width - 2. * s.s4,
            a.heading + s.s1,
        );
        line_label(
            c,
            title,
            &self.coach,
            a.heading,
            FontWeight::SemiBold,
            p.text,
            true,
        );
        line_label(
            c,
            Rect::new(title.x, title.bottom(), title.width, a.copy + s.s2),
            &self.caption(),
            a.copy,
            FontWeight::Regular,
            p.muted,
            true,
        );
        if self.cells.is_empty() {
            return;
        }
        let map = Rect::new(
            self.cells[0].x - s.s3,
            r.y + Self::header(t) - s.s2,
            self.cells[3].right() - self.cells[0].x + 2. * s.s3,
            self.room(t) + s.s2,
        );
        let arch = corners.inner(s.s3);
        c.fill_rounded_rect(map, arch, p.surface_sunken);
        let blue = data_color(t, 0);
        for (i, &cell) in self.cells.iter().enumerate() {
            if matches!(i % 4, 0 | 3) {
                let x = if i % 4 == 0 {
                    map.x + s.s0_5
                } else {
                    map.right() - s.s1_5
                };
                c.fill_rounded_rect(
                    Rect::new(x, cell.y + s.s2, s.s1, cell.height - s.s4),
                    CornerRadii::all(t.radii.pill),
                    p.surface.mix(blue, 0.58),
                );
            }
            if self.seats[i].is_empty() {
                continue;
            }
            let selected = self.selected.contains(&self.seats[i]);
            let free = self.free(i);
            let edge = if selected {
                p.accent_ink
            } else if free {
                p.muted
            } else {
                p.border
            };
            let fill = if self.pressed == Some(i) {
                p.press
            } else if selected {
                p.accent
            } else if self.hover == Some(i) {
                p.hover
            } else if free {
                p.surface
            } else {
                p.border_subtle
            };
            let shape = CornerRadii::all(t.radii.md);
            let base = cell.inset(Insets::symmetric(s.s1, s.s0_5));
            // Armrests and the back edge distinguish each seat from a key.
            for x in [base.x - s.s1, base.right()] {
                let arm = Rect::new(x, base.y + s.s3, s.s1, base.height - s.s4);
                c.fill_rounded_rect(arm, CornerRadii::all(t.radii.pill), edge.mix(fill, 0.36));
            }
            c.fill_rounded_rect(base, shape, edge);
            let cushion = Rect::new(base.x, base.y, base.width, base.height - s.s1);
            c.fill_rounded_rect(cushion, shape, fill);
            c.stroke_rounded_rect(cushion, shape, t.border_width(), edge);
            if free {
                let ink = if selected && self.pressed != Some(i) {
                    p.accent_text
                } else {
                    p.text
                };
                let mut place = cushion;
                if let Some(detail) = self.details.get(&self.seats[i]) {
                    place.height *= 0.5;
                    let mut lower = place;
                    lower.y += place.height - s.s0_5;
                    place.y += s.s0_5;
                    line_label(c, lower, detail, a.label, FontWeight::Regular, ink, true);
                }
                line_label(
                    c,
                    place,
                    &self.seats[i],
                    a.copy,
                    FontWeight::SemiBold,
                    ink,
                    true,
                );
                if selected {
                    let mid = base.center();
                    c.draw_line(
                        Point::new(mid.x - s.s2, base.bottom() - s.s1),
                        Point::new(mid.x + s.s2, base.bottom() - s.s1),
                        t.focus_width,
                        ink,
                    );
                }
            } else {
                draw_icon(
                    c,
                    Rect::new(
                        cushion.center().x - s.s2,
                        cushion.center().y - s.s2,
                        s.s4,
                        s.s4,
                    ),
                    IconName::Close,
                    t.focus_width,
                    p.muted,
                );
            }
            if !self.pair_focus && self.cursor == Some(i) && ctx.is_focus_visible(self.id) {
                c.draw_focus_ring(base, shape, t.focus_width, t.focus_offset, p.focus);
            }
        }
        let y = map.bottom() + s.s2;
        let legend = [
            ("Open", p.muted),
            ("Yours", p.accent_ink),
            ("Taken", p.border_strong),
        ];
        let stride = (map.width / 3.).min(s.s8 * 3.);
        for (i, (word, ink)) in legend.iter().enumerate() {
            let mid = Point::new(r.center().x + (i as f32 - 1.) * stride, y + s.s3);
            let width = crate::font::measure_text(word, a.label, FontWeight::Medium)
                .width
                .ceil()
                + s.s1;
            let x = mid.x - (width + s.s4 + s.s1) * 0.5;
            let key = Rect::new(x, mid.y - s.s1_5, s.s3, s.s3);
            if i == 2 {
                draw_icon(c, key, IconName::Close, t.focus_width, p.muted);
            } else if i == 1 {
                c.fill_rounded_rect(key, CornerRadii::all(t.radii.xs), *ink);
            } else {
                c.stroke_rounded_rect(key, CornerRadii::all(t.radii.xs), t.border_width(), *ink);
            }
            line_label(
                c,
                Rect::new(key.right() + s.s1_5, y, width, s.s6),
                word,
                a.label,
                FontWeight::Medium,
                p.muted,
                false,
            );
        }
        if self.party == 2 {
            self.pair.paint(c, &self.pair_context(ctx));
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let Some(i) = self.cursor else {
            return EventResponse::IGNORED;
        };
        let focus = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        let pair = self.party == 2 && !self.pair.is_disabled();
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if ctx.focused.is_none()
                || (ctx.is_focused(self.id) && pair && self.pair_focus == modifiers.shift)
            {
                self.pair_focus = pair
                    && if ctx.focused.is_none() {
                        modifiers.shift
                    } else {
                        !modifiers.shift
                    };
                return focus;
            }
            return EventResponse::IGNORED;
        }
        let extra = if pair {
            let result = self.pair.handle_event(e, &self.pair_context(ctx));
            if result.handled {
                return self.pair_response(result);
            }
            result
        } else {
            EventResponse::IGNORED
        };
        match *e {
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) && !self.pair_focus => {
                let n = self.seats.len();
                let target = match key {
                    Key::ArrowLeft => (0..i).rev().find(|&j| self.free(j)),
                    Key::ArrowRight => (i + 1..n).find(|&j| self.free(j)),
                    Key::ArrowUp => (0..i).rev().find(|&j| j % 4 == i % 4 && self.free(j)),
                    Key::ArrowDown => (i + 1..n).find(|&j| j % 4 == i % 4 && self.free(j)),
                    Key::Home => (0..n).find(|&j| self.free(j)),
                    Key::End => (0..n).rev().find(|&j| self.free(j)),
                    Key::Character(' ') | Key::Enter => {
                        self.toggle(i);
                        None
                    }
                    _ => return EventResponse::IGNORED,
                };
                if target.is_some() {
                    self.cursor = target;
                }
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
                self.pair_focus = false;
                self.cursor = self.pressed;
                return focus;
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(pos);
                return EventResponse {
                    needs_repaint: old != self.hover,
                    cursor: self.hover.map(|_| crate::input::CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                }
                .merge(extra);
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed.is_some() => {
                if let Some(i) = self.pressed.take().filter(|&j| Some(j) == self.hit(pos)) {
                    self.toggle(i);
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
            _ => return extra,
        }
        EventResponse::HANDLED_REPAINT.merge(extra)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if id == self.pair.id() && self.party == 2 && !self.pair.is_disabled() {
            let result = self
                .pair
                .handle_accessibility_action(id, a, &self.pair_context(ctx));
            return self.pair_response(result);
        }
        if matches!(a, AccessAction::Press | AccessAction::Focus) {
            if let Some(i) =
                (0..self.seats.len()).find(|&i| self.id.derived(i as u32) == id && self.free(i))
            {
                self.pair_focus = false;
                self.cursor = Some(i);
                if *a == AccessAction::Press {
                    self.toggle(i);
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        crate::widget::keyboard_action(self, id, a, ctx)
    }
}
