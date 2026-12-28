//! A time cursor shared by six illustrated observation logs.
use super::*;
mod indoors;
mod outdoors;
pub use indoors::*;
pub use outdoors::*;

trait Subject {
    const NAME: &'static str;
    const METRIC: &'static str;
    const HUE: usize;
    fn amount(&self) -> f32;
    fn value(&self) -> String;
    fn detail(&self) -> String;
    fn draw(&self, f: &mut Field<'_, '_>, ink: Tones<'_>, phase: f32);
    fn active(&self) -> bool {
        false
    }
}

/// One session of observations. Use the subject aliases, for example [StarterRise].
/// Times are minutes since the session began, including across midnight.
pub struct WorldLog<T> {
    card: GlanceCard,
    id: WidgetId,
    data: Vec<(u32, T)>,
    index: usize,
    change: Option<usize>,
    controls: Controls,
    browse: Browse,
    visible: Cell<bool>,
    reduced: bool,
    phase: f32,
    now: u32,
}

impl<T> WorldLog<T> {
    /// Open at the latest reading through `now`. For equal minutes the last update wins.
    pub fn new(now: u32, readings: impl IntoIterator<Item = (u32, T)>) -> Self {
        let mut log = Self {
            card: GlanceCard::new(),
            id: WidgetId::next(),
            data: Vec::new(),
            index: 0,
            change: None,
            controls: Controls::default(),
            browse: Browse::default(),
            visible: Cell::new(true),
            reduced: false,
            phase: 0.,
            now,
        };
        log.set_readings(now, readings);
        log
    }
    glance_accessors!();
    /// Replace the session. Follow the latest sample unless browsing an earlier minute.
    pub fn set_readings(&mut self, now: u32, readings: impl IntoIterator<Item = (u32, T)>) {
        let cursor = self
            .data
            .get(self.index)
            .filter(|_| self.index + 1 < self.data.len())
            .map(|v| v.0);
        self.now = now;
        self.data = readings
            .into_iter()
            .filter(|v| v.0 <= now)
            .collect::<std::collections::BTreeMap<_, _>>()
            .into_iter()
            .collect();
        let end = cursor.map_or(self.data.len(), |minute| {
            self.data.partition_point(|v| v.0 <= minute)
        });
        self.select(end.saturating_sub(1));
        self.change = None;
        // Cancel a pending drag against the old timeline without stealing the keyboard.
        let focus = self.controls.focused();
        self.controls.deactivate();
        if self.data.len() > 1 {
            self.controls.set_focus(focus);
        }
    }
    /// Show an index in chronological order without reporting a user action.
    pub fn select(&mut self, index: usize) {
        self.browse.drag = None;
        self.index = index.min(self.data.len().saturating_sub(1));
    }
    /// Chronological index of the visible observation, if any.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        (self.card.state().has_value() && !self.data.is_empty()).then_some(self.index)
    }
    /// Take the index last selected by a person.
    pub fn take_change(&mut self) -> Option<usize> {
        self.change.take()
    }
}

fn elapsed(m: u32) -> String {
    format!("{}:{:02}", m / 60, m % 60)
}

impl<T> WorldLog<T> {
    fn running(&self) -> bool
    where
        T: Subject,
    {
        !self.reduced
            && self.card.state().is_live()
            && self
                .data
                .get(self.index)
                .is_some_and(|(at, v)| *at == self.now && v.active())
    }
    fn status(&self) -> Option<&str> {
        match self.card.state() {
            GlanceState::Live => self.data.is_empty().then_some("No readings"),
            GlanceState::Missing(s) if s.trim().is_empty() => Some("No readings"),
            GlanceState::Stale(s) if s.trim().is_empty() => Some("Stale"),
            GlanceState::Offline(s) if s.trim().is_empty() => Some("Offline"),
            state => state.words(),
        }
    }
    fn summary(&self) -> String
    where
        T: Subject,
    {
        let reading = if self.selected().is_some() {
            let (at, v) = &self.data[self.index];
            format!(
                "{} {}, {}, {} hours {} minutes elapsed",
                T::METRIC,
                v.value(),
                v.detail(),
                at / 60,
                at % 60
            )
        } else {
            "—".into()
        };
        spoken([T::NAME, &reading, self.status().unwrap_or_default()])
    }
    fn act(&mut self, a: Act) {
        if !self.card.state().is_live() {
            return;
        }
        let r = self.controls.rect(0);
        let track = self.browse.track;
        let data = &self.data;
        let i = self.index;
        let chart = self.card.size() == GlanceSize::Large;
        if let Some(next) = self.browse.choice(a, r, i, data.len(), |p| {
            if chart {
                let start = data[0].0;
                let minute = start as f64
                    + ((p.x - track.x) / track.width).clamp(0., 1.) as f64
                        * (data[data.len() - 1].0 - start) as f64;
                data.iter()
                    .enumerate()
                    .min_by(|(_, a), (_, b)| {
                        (a.0 as f64 - minute)
                            .abs()
                            .total_cmp(&(b.0 as f64 - minute).abs())
                    })
                    .map(|(j, _)| j)
            } else if p.x < r.center().x {
                Some(i.checked_sub(1).unwrap_or(data.len() - 1))
            } else {
                Some((i + 1) % data.len())
            }
        }) {
            self.index = next;
            self.change = Some(next);
        }
    }
}
impl<T: Subject> Widget for WorldLog<T> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let size = self.card.begin(r, ctx);
        let t = ctx.theme;
        self.reduced = t.motion.reduced;
        self.controls.start();
        let name = self.summary();
        let a = room(&self.card, t);
        let target = if size == GlanceSize::Large {
            bottom(a, t.control_heights.touch + t.spacing.s8)
        } else {
            a
        };
        self.browse.track = target.inset(Insets::symmetric(t.spacing.s2, 0.));
        if self.card.state().is_live() && self.data.len() > 1 {
            self.browse.bind(
                &mut self.controls,
                &format!("{} history", T::NAME),
                target,
                (self.index, self.data.len()),
                name.clone(),
                t,
            );
        } else {
            self.controls.deactivate();
            self.browse.drag = None;
        }
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .live(crate::LivePoliteness::Polite),
            )
            .with_contrast(t.palette.muted, t.palette.surface, false)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let shown = c.current_clip().intersection(&self.card.bounds()).is_some();
        self.visible.set(shown);
        if !shown {
            return;
        }
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let a = room(&self.card, t);
        if self.selected().is_some() {
            self.present(c, t, a);
        } else {
            value(c, top(a, a.height * 0.5), T::NAME, t, 0.5);
            strong(c, bottom(a, a.height * 0.5), "—", t, 0.5);
        }
        if let Some(status) = self.status() {
            note(
                c,
                bottom(self.card.content(t), t.spacing.s6),
                status,
                t,
                0.5,
            );
        }
        if self.controls.has(0) {
            let look = self.controls.look(self.id, 0, ctx);
            let r = self.controls.rect(0);
            let round = CornerRadii::all(t.radii.md);
            if look.press || look.hover {
                c.stroke_rounded_rect(
                    r,
                    round,
                    t.input_border_width(),
                    if look.press {
                        t.palette.text
                    } else {
                        t.palette.border
                    },
                );
            }
            if look.focus {
                c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, t.palette.focus);
            }
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.visible.get() && !self.reduced && (self.card.is_moving() || self.running())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        (self.wants_tick() && !self.card.is_moving()).then_some(50.)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.reduced = ctx.theme.motion.reduced;
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(a) = act {
            self.act(a);
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
            if self.visible.get() && self.running() {
                self.phase = (self.phase + dt_ms.max(0.) * TAU / 4000.) % TAU;
                response.needs_repaint = true;
            }
        }
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}

impl<T> WorldLog<T> {
    fn present(&self, c: &mut Canvas<'_>, t: &Theme, a: Rect)
    where
        T: Subject,
    {
        let (at, item) = &self.data[self.index];
        let s = t.spacing;
        let clock = elapsed(*at);
        let number = item.value();
        let detail = item.detail();
        let n = self.data.len();
        let picture = match self.card.size() {
            GlanceSize::Small => {
                let caption = T::METRIC;
                let old = self.index + 1 < n;
                let mut art = a;
                if old {
                    let header = line(t) + s.s1;
                    note(c, top(a, header), &clock, t, 0.5);
                    art = bottom(a, a.height - header);
                }
                let label = line(t) + s.s1;
                let h = (t.type_scale.display * 1.5).min(a.height * 0.34);
                note(c, bottom(a, label), caption, t, 0.5);
                strong(c, top(bottom(a, h + label), h), &number, t, 0.5);
                top(art, art.height - h - label - s.s1)
            }
            GlanceSize::Medium => {
                let w = (a.width * 0.49)
                    .max(t.type_scale.copy * 9.)
                    .min(a.width * 0.62);
                let words = left(a, w);
                let step = (line(t) + s.s1).min(a.height * 0.21);
                let title_size = [t.type_scale.copy_lg, t.type_scale.copy, t.type_scale.label]
                    .into_iter()
                    .find(|size| {
                        font::measure_text(T::METRIC, *size, FontWeight::SemiBold).width <= w
                            && font::line_height(*size) <= step
                    })
                    .unwrap_or(t.type_scale.label);
                text(
                    c,
                    top(words, step),
                    T::METRIC,
                    (title_size, FontWeight::SemiBold),
                    t.palette.text,
                    0.,
                );
                let h = (a.height - step * 3. - s.s3).max(a.height * 0.3);
                strong(c, Rect::new(a.x, a.y + step, w, h), &number, t, 0.);
                note(c, Rect::new(a.x, a.y + step + h, w, step), &detail, t, 0.);
                let base = bottom(words, step);
                note(c, base, &clock, t, 0.);
                let skip =
                    font::measure_text(&clock, t.type_scale.label, FontWeight::Medium).width + s.s2;
                if skip < w {
                    dots(c, right(base, w - skip), self.index, n, t);
                }
                // At large type, center a square vignette in the remaining column.
                let mut art = right(a, a.width - w - s.s2);
                if art.height > art.width {
                    art.y += (art.height - art.width) * 0.5;
                    art.height = art.width;
                }
                art
            }
            GlanceSize::Large => {
                let header = top(a, font::line_height(t.type_scale.copy_lg) + s.s1);
                let time = font::measure_text(&clock, t.type_scale.copy, FontWeight::SemiBold)
                    .width
                    .ceil();
                value(c, left(header, header.width - time - s.s2), T::NAME, t, 0.);
                text(
                    c,
                    right(header, time),
                    &clock,
                    (t.type_scale.copy, FontWeight::SemiBold),
                    t.palette.text,
                    1.,
                );
                let plot = self.browse.track;
                let h = (t.type_scale.display * 2. + s.s2).min(a.height * 0.23);
                let info = Rect::new(a.x, plot.y - s.s2 - h, a.width, h);
                let label = line(t) + s.s1;
                let detail_size =
                    if font::measure_text(&detail, t.type_scale.copy, FontWeight::Medium).width
                        <= info.width * 0.55
                    {
                        t.type_scale.copy
                    } else {
                        t.type_scale.label
                    };
                let need = font::measure_text(&detail, detail_size, FontWeight::Medium)
                    .width
                    .ceil()
                    .max(
                        font::measure_text(T::METRIC, t.type_scale.label, FontWeight::Medium)
                            .width
                            .ceil(),
                    );
                let side = right(info, need.min(info.width * 0.6));
                note(c, top(side, side.height * 0.5), T::METRIC, t, 1.);
                text(
                    c,
                    bottom(side, side.height * 0.5),
                    &detail,
                    (detail_size, FontWeight::Medium),
                    t.palette.text,
                    1.,
                );
                strong(
                    c,
                    left(info, info.width - side.width - s.s1),
                    &number,
                    t,
                    0.,
                );
                self.chart(c, t, top(plot, plot.height - label - s.s2));
                let times = bottom(plot, label);
                note(
                    c,
                    left(times, times.width * 0.5),
                    &elapsed(self.data[0].0),
                    t,
                    0.,
                );
                if n > 1 {
                    note(
                        c,
                        right(times, times.width * 0.5),
                        &elapsed(self.data[n - 1].0),
                        t,
                        1.,
                    );
                }
                Rect::new(
                    a.x,
                    header.bottom() + s.s2,
                    a.width,
                    info.y - header.bottom() - s.s2 * 2.,
                )
            }
        };
        let ink = Tones::new(t, &self.card);
        let phase = if self.running() { self.phase } else { 0. };
        self.card.paint_picture(c, picture, [], t, |c, r| {
            item.draw(&mut Field::new(c, r, 100.), ink, phase);
        });
    }

    // Separate stems preserve gaps in the observations. The ring marks the cursor.
    fn chart(&self, c: &mut Canvas<'_>, t: &Theme, r: Rect)
    where
        T: Subject,
    {
        let s = t.spacing;
        let p = &t.palette;
        let first = self.data[0].0;
        let span = (self.data[self.data.len() - 1].0 - first).max(1);
        let (low, high) = self.data.iter().fold((0f32, 0f32), |(lo, hi), (_, v)| {
            (lo.min(v.amount()), hi.max(v.amount()))
        });
        let range = (high - low).max(1.);
        let color = self
            .card
            .state()
            .tint(crate::widgets::glance::glance_color(t, T::HUE), t);
        let color = if color.contrast_ratio(p.surface) >= 3. {
            color
        } else {
            p.muted
        };
        let mut selected = r.center();
        let y = |v: f32| r.bottom() - s.s1 - (r.height - 2. * s.s1) * (v - low) / range;
        c.draw_line(
            Point::new(r.x, y(0.)),
            Point::new(r.right(), y(0.)),
            t.border_width(),
            p.border,
        );
        for (i, (at, v)) in self.data.iter().enumerate() {
            let x = r.x + r.width * (*at - first) as f32 / span as f32;
            let at = Point::new(x, y(v.amount()));
            c.draw_line(Point::new(x, y(0.)), at, s.s1, color);
            c.fill_circle(at, s.s0_5, color);
            if i == self.index {
                selected = at;
            }
        }
        c.fill_circle(selected, s.s2, p.surface);
        c.fill_circle(selected, s.s1_5, p.text);
        c.fill_circle(selected, s.s0_5, p.surface);
    }
}

// Soft wash behind an illustration. The picture clip owns the sky and every glow.
fn sky(f: &mut Field<'_, '_>, above: Color, below: Color) {
    let r = f.c.current_clip();
    f.c.fill_rect(r, above);
    f.light((0., 106.), [340., 148.], below, 1.);
}
