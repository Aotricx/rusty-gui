//! A time cursor shared by six illustrated observation logs.
use super::*;
mod indoors;
mod outdoors;
pub use self::indoors::*;
pub use self::outdoors::*;

trait Subject: Sized {
    const NAME: &'static str;
    const METRIC: &'static str;
    fn value(&self) -> String;
    fn detail(&self) -> String;
    fn context(&self, log: &WorldLog<Self>) -> String;
    fn track(r: Rect) -> Rect;
    fn when(minute: u32) -> String {
        format!("After {}", elapsed(minute))
    }
    fn pick(log: &WorldLog<Self>, x: f32) -> usize {
        log.nearest(x)
    }
    fn paint(&self, log: &WorldLog<Self>, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>);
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
    flue: Option<(i16, i16)>,
    refuel: Option<u32>,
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
            flue: None,
            refuel: None,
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
    match (m / 60, m % 60) {
        (0, n) => format!("{n} min"),
        (h, 0) => format!("{h} h"),
        (h, n) => format!("{h} h {n} min"),
    }
}

fn day(m: u32) -> String {
    format!("Day {}", m / 1440)
}

fn stage(card: &GlanceCard, t: &Theme) -> Rect {
    let mut r = card.bounds().inset(Insets::all(GlanceCard::margin(t)));
    if !card.state().is_live() {
        r.height = (r.height - t.spacing.s8).max(0.);
    }
    r
}

// The same scale locates both a mark on the canvas and its pointer target.
fn fraction(r: Rect, x: f32) -> f32 {
    ((x - r.x) / r.width.max(1.)).clamp(0., 1.)
}
fn area(r: Rect, [x, y, w, h]: [f32; 4]) -> Rect {
    Rect::new(
        r.x + r.width * x / 100.,
        r.y + r.height * y / 100.,
        r.width * w / 100.,
        r.height * h / 100.,
    )
}

impl<T> WorldLog<T> {
    fn minute(&self) -> u32 {
        self.data[self.index].0
    }
    fn x(&self, j: usize) -> f32 {
        let track = self.browse.track;
        let first = self.data[0].0;
        let span = self.data[self.data.len() - 1].0 - first;
        track.x
            + track.width
                * if span == 0 {
                    0.5
                } else {
                    (self.data[j].0 - first) as f32 / span as f32
                }
    }
    fn nearest(&self, x: f32) -> usize {
        let j = self.data.partition_point(|(at, _)| {
            let r = self.browse.track;
            ((*at - self.data[0].0) as f32)
                < fraction(r, x) * (self.data[self.data.len() - 1].0 - self.data[0].0) as f32
        });
        if j == 0 || (j < self.data.len() && self.x(j) - x < x - self.x(j - 1)) {
            j
        } else {
            j - 1
        }
    }
    fn previous(&self) -> Option<&T> {
        self.index.checked_sub(1).map(|j| &self.data[j].1)
    }
}

// Fit to a measured line, including at enlarged type. Keep the prominent
// reading heavier and the metadata quieter even against a changing sky.
#[derive(Clone, Copy)]
struct Lettering<'a> {
    r: Rect,
    t: &'a Theme,
    ink: Color,
}
impl<'a> Lettering<'a> {
    fn new(r: Rect, i: Tones<'a>, ground: Color) -> Self {
        Self {
            r,
            t: i.t,
            ink: ink_on(ground, i.t),
        }
    }
    fn write(self, c: &mut Canvas<'_>, place: [f32; 4], words: &str, align: f32, hero: bool) {
        let a = self.t.type_scale;
        let r = area(self.r, place);
        let weight = if hero {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        };
        let start = if hero { a.display * 1.75 } else { a.copy };
        let mut size = start;
        while size > 12.
            && (font::measure_text(words, size, weight).width.ceil() > r.width
                || font::line_height(size) > r.height)
        {
            size = (size - 1.).max(12.);
        }
        text(c, self.t, r, words, (size, weight), self.ink, align);
    }
    fn big(self, c: &mut Canvas<'_>, place: [f32; 4], words: &str, align: f32) {
        self.write(c, place, words, align, true);
    }
    // Letters are wider on some systems. Say it shorter before cutting it off.
    fn say_or(self, c: &mut Canvas<'_>, place: [f32; 4], words: &str, short: &str, align: f32) {
        let room = area(self.r, place).width;
        let wide = font::measure_text(words, 12., FontWeight::Medium)
            .width
            .ceil()
            > room;
        self.say(c, place, if wide { short } else { words }, align);
    }
    fn say(self, c: &mut Canvas<'_>, place: [f32; 4], words: &str, align: f32) {
        self.write(c, place, words, align, false);
    }
}

// Opaque ramps use one interpolated axis. A large sky never magnifies a
// small square texture. Reserve the point lights for sparks and insects.
fn wash(c: &mut Canvas<'_>, r: Rect, start: Color, end: Color, across: bool) {
    let key = (
        "world wash",
        [start.r, start.g, start.b, end.r, end.g, end.b],
        across,
    );
    if let Some(image) = crate::widgets::glance::home_parts::kept(key, || {
        let mut pixels = Vec::with_capacity(1024);
        for j in 0..256 {
            let v = start.mix(end, j as f32 / 255.);
            pixels.extend([v.r, v.g, v.b, 255]);
        }
        let (w, h) = if across { (256, 1) } else { (1, 256) };
        crate::scene::ImageData::new(w, h, pixels)
    }) {
        c.draw_shared_image(&image, r, r, CornerRadii::all(0.), 1.);
    }
}
// A smooth, device-independent pool of light for a large surface. Cache the
// falloff separately from opacity so a changing flame can reuse its texture.
fn bloom(c: &mut Canvas<'_>, r: Rect, hue: Color, power: f32) {
    let key = ("world bloom", hue.r, hue.g, hue.b);
    const SIDE: u32 = 384;
    if let Some(image) = crate::widgets::glance::home_parts::kept(key, || {
        let mut rgba = Vec::with_capacity((SIDE * SIDE * 4) as usize);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let axis = |v: u32| (v as f32 + 0.5) * 2. / SIDE as f32 - 1.;
                let a = (1. - axis(x).powi(2) - axis(y).powi(2)).max(0.).powi(2);
                rgba.extend([hue.r, hue.g, hue.b, (a * 255.).round() as u8]);
            }
        }
        crate::scene::ImageData::new(SIDE, SIDE, rgba)
    }) {
        c.draw_shared_image(&image, r, r, CornerRadii::all(0.), power);
    }
}
fn cursor(c: &mut Canvas<'_>, p: Point, t: &Theme, ink: Color, ground: Color) {
    c.fill_circle(p, t.spacing.s1_5, ink);
    c.fill_circle(p, t.spacing.s1, ground);
    c.fill_circle(p, t.spacing.s0_5, ink);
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
            let v = &self.data[self.index].1;
            format!(
                "{} {}, {}, {}",
                T::METRIC,
                v.value(),
                v.detail(),
                v.context(self)
            )
        } else {
            "—".into()
        };
        spoken([T::NAME, &reading, self.status().unwrap_or_default()])
    }
    fn act(&mut self, a: Act)
    where
        T: Subject,
    {
        if !self.card.state().is_live() {
            return;
        }
        let r = self.controls.rect(0);
        let count = self.data.len();
        let i = self.index;
        let chart = self.card.size() == GlanceSize::Large;
        let mut browse = std::mem::take(&mut self.browse);
        self.browse.track = browse.track;
        let choice = browse.choice(a, r, i, count, |p| {
            if chart {
                Some(T::pick(self, p.x))
            } else if p.x < r.center().x {
                Some(i.checked_sub(1).unwrap_or(count - 1))
            } else {
                Some((i + 1) % count)
            }
        });
        self.browse = browse;
        if let Some(next) = choice {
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
        let area = stage(&self.card, t);
        self.browse.track = T::track(area);
        let mut target = room(&self.card, t);
        if size == GlanceSize::Large {
            let track = self.browse.track;
            let h = track.height.max(t.control_heights.touch).min(target.height);
            target.y =
                (track.center().y - h * 0.5).clamp(target.y, (target.bottom() - h).max(target.y));
            target.height = h;
        }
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
        // Equal consecutive readings still need visible feedback when stepping back.
        let review = (self.card.size() == GlanceSize::Small
            && self.card.state().is_live()
            && self.index + 1 < self.data.len())
        .then(|| T::when(self.minute()));
        if self.selected().is_some() {
            let mut picture = stage(&self.card, t);
            if review.is_some() {
                picture.height = (picture.height - t.spacing.s8).max(0.);
            }
            let ink = Tones::new(t, &self.card);
            self.card.paint_picture(c, picture, [], t, |c, r| {
                self.data[self.index].1.paint(self, c, r, ink);
            });
        } else {
            value(c, top(a, a.height * 0.5), T::NAME, t, 0.5);
            strong(c, bottom(a, a.height * 0.5), "—", t, 0.5);
        }
        if let Some(status) = self.status().or(review.as_deref()) {
            note(
                c,
                bottom(
                    self.card.bounds().inset(Insets::all(t.spacing.s2)),
                    t.spacing.s6,
                ),
                status,
                t,
                0.5,
            );
        }
        if self.controls.has(0) {
            let look = self.controls.look(self.id, 0, ctx);
            let r = stage(&self.card, t);
            let round = CornerRadii::all(t.radii.xxl).inner(GlanceCard::margin(t));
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
