//! A run, a ride or a hike: where it went and how high.
use super::{home_parts::kept, line::*, scrub::Scrub, *};
use crate::{AccessAction, scene::ImageData};

const PICTURE: usize = 0;
const TITLE: usize = 1;
const DETAIL: usize = 2;
const FACTS: usize = 3;
const PROFILE: usize = 4;
/// The track is drawn and read at this many places, evenly apart.
const PLACES: usize = 121;
/// How flat the ground is drawn: one is seen from above, zero from the side.
const TILT: f32 = 0.5;
/// Heights are drawn as if there were at least this many meters between the lowest and the
/// highest place, so that a flat way looks flat.
const FLAT: f32 = 40.;

/// A place of a track.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackPoint {
    /// Where it is in meters, to the right for east and down for south.
    pub at: Point,
    /// The height in meters.
    pub height: f32,
}
impl TrackPoint {
    /// A place `east` and `south` of any point you choose, and its height, all in meters.
    #[must_use]
    pub fn new(east: f32, south: f32, height: f32) -> Self {
        Self {
            at: Point::new(east, south),
            height,
        }
    }
    fn is_finite(&self) -> bool {
        self.at.x.is_finite() && self.at.y.is_finite() && self.height.is_finite()
    }
}

/// A run, a ride or a hike. The track stands in space as high as the ground was, and in the large
/// size a hand goes along the heights and shows each place on both pictures.
///
/// Add places while it goes on, and the end of the track glides along.
pub struct TrackCard {
    card: GlanceCard,
    id: WidgetId,
    title: String,
    line: Line,
    heights: Vec<f32>,
    /// The places that are drawn, with their heights.
    places: Vec<(Point, f32)>,
    shown: Glide,
    view: f32,
    headline: (String, String),
    facts: Vec<(String, String)>,
    profile_name: String,
    format: Box<dyn Fn(f32, f32) -> String>,
    scrub: Scrub,
}
impl TrackCard {
    /// A track through `points`, in the order they were reached.
    pub fn new(points: impl IntoIterator<Item = TrackPoint>) -> Self {
        let mut card = Self {
            card: GlanceCard::new(),
            id: WidgetId::next(),
            title: "Track".into(),
            line: Line::default(),
            heights: Vec::new(),
            places: Vec::new(),
            shown: Glide::default(),
            view: -30_f32.to_radians(),
            headline: Default::default(),
            facts: Vec::new(),
            profile_name: "Heights along the way".into(),
            format: Box::new(|meters, height| {
                format!("{:.1} km  ·  {height:.0} m", meters / 1000.)
            }),
            scrub: Scrub::default(),
        };
        card.set_track(points);
        card.shown = Glide::at(card.line.length());
        card
    }
    glance_accessors!();
    /// The name of the card for screen readers.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    /// The main number and a few words, such as "8.4 km" and "Morning run".
    #[must_use]
    pub fn with_headline(mut self, number: impl Into<String>, words: impl Into<String>) -> Self {
        self.set_headline(number, words);
        self
    }
    /// Changes the main number and its words.
    pub fn set_headline(&mut self, number: impl Into<String>, words: impl Into<String>) {
        self.headline = (number.into(), words.into());
    }
    /// Names and values, the most important first, such as "Time" and "46:12". Medium shows two
    /// of them and Large three.
    #[must_use]
    pub fn with_facts<N: Into<String>, V: Into<String>>(
        mut self,
        facts: impl IntoIterator<Item = (N, V)>,
    ) -> Self {
        self.set_facts(facts);
        self
    }
    /// Changes the names and values.
    pub fn set_facts<N: Into<String>, V: Into<String>>(
        &mut self,
        facts: impl IntoIterator<Item = (N, V)>,
    ) {
        let own = |(n, v): (N, V)| (n.into(), v.into());
        self.facts = facts.into_iter().map(own).collect();
    }
    /// Turns the track clockwise by `degrees`. Without this it is seen from the south-east.
    #[must_use]
    pub fn with_view(mut self, degrees: f32) -> Self {
        if degrees.is_finite() {
            self.view = degrees.to_radians();
        }
        self
    }
    /// The spoken name of the height profile.
    #[must_use]
    pub fn with_profile_name(mut self, name: impl Into<String>) -> Self {
        self.profile_name = name.into();
        self
    }
    /// Writes a place in your units, from its way since the start and its height, in meters.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(f32, f32) -> String + 'static) -> Self {
        self.format = Box::new(format);
        self
    }
    /// Replaces the track. A longer one grows from where the last one ended.
    pub fn set_track(&mut self, points: impl IntoIterator<Item = TrackPoint>) {
        let mut kept: Vec<TrackPoint> = Vec::new();
        for p in points.into_iter().filter(TrackPoint::is_finite) {
            // Standing still adds nothing to the way.
            if kept.last().is_none_or(|q| length(sub(p.at, q.at)) > 0.01) {
                kept.push(p);
            }
        }
        self.line = Line::new(kept.iter().map(|p| p.at));
        self.heights = kept.iter().map(|p| p.height).collect();
        self.measure_places();
        self.shown.go(self.line.length(), 1000.);
    }
    /// The way from the start to the end in meters, over flat ground.
    #[must_use]
    pub fn distance(&self) -> f32 {
        self.line.length()
    }
    /// The way since the start and the height of the place that somebody looks at, in meters.
    #[must_use]
    pub fn looked_at(&self) -> Option<(f32, f32)> {
        let i = self.scrub.at?;
        self.places.get(i).map(|p| (self.far(i), p.1))
    }
    /// Shows the place at a way since the start, in meters, as if somebody looked at it, or none.
    /// Use it to follow another picture of the same track.
    pub fn look_at(&mut self, meters: Option<f32>) {
        let whole = self.line.length();
        self.scrub.at = meters
            .filter(|m| m.is_finite() && whole > 0.)
            .map(|m| ((m / whole).clamp(0., 1.) * (PLACES - 1) as f32).round() as usize);
    }
    fn far(&self, i: usize) -> f32 {
        self.line.length() * i as f32 / (PLACES - 1) as f32
    }
    fn measure_places(&mut self) {
        self.places.clear();
        if self.line.points.len() < 2 || self.line.length() <= 0. {
            return;
        }
        let mut k = 0;
        for i in 0..PLACES {
            let far = self.far(i);
            while k + 2 < self.line.at.len() && self.line.at[k + 1] < far {
                k += 1;
            }
            let (a, b) = (self.line.at[k], self.line.at[k + 1]);
            let part = ((far - a) / (b - a).max(1e-4)).clamp(0., 1.);
            let height = self.heights[k] + (self.heights[k + 1] - self.heights[k]) * part;
            self.places.push((self.line.place(far).0, height));
        }
    }
    /// The lowest and the highest place.
    fn range(&self) -> (f32, f32) {
        let start = (f32::INFINITY, f32::NEG_INFINITY);
        self.places
            .iter()
            .fold(start, |(low, high), p| (low.min(p.1), high.max(p.1)))
    }
    /// How many places the glide has reached, with the part of the next one.
    fn reached(&self) -> f32 {
        let whole = self.line.length().max(1e-3);
        (self.shown.value() / whole).clamp(0., 1.) * (PLACES - 1) as f32
    }
    /// Each place on the ground and on the track above it, inside `r`.
    fn stand(&self, r: Rect) -> Vec<(Point, Point)> {
        let (low, high) = self.range();
        let relief = r.height * 0.32;
        let lift = relief / (high - low).max(FLAT);
        let foot = r.height * 0.07;
        let ground: Vec<_> = self
            .places
            .iter()
            .map(|(p, _)| {
                let q = rotated(*p, self.view);
                Point::new(q.x, q.y * TILT)
            })
            .collect();
        let first = ground.first().copied().unwrap_or(Point::ZERO);
        let (mut a, mut b) = (first, first);
        for p in &ground {
            a = Point::new(a.x.min(p.x), a.y.min(p.y));
            b = Point::new(b.x.max(p.x), b.y.max(p.y));
        }
        let tall = (high - low) * lift + foot;
        let scale =
            (r.width / (b.x - a.x).max(1.)).min((r.height - tall).max(1.) / (b.y - a.y).max(1.));
        let left = r.center().x - (b.x - a.x) * scale * 0.5;
        // What is left over stands above and below in equal parts.
        let used = (b.y - a.y) * scale;
        let top = r.y + tall + (r.height - tall - used) * 0.5;
        ground
            .iter()
            .zip(&self.places)
            .map(|(p, (_, height))| {
                let foot_at = Point::new(left + (p.x - a.x) * scale, top + (p.y - a.y) * scale);
                let up = foot + (height - low) * lift;
                (foot_at, Point::new(foot_at.x, foot_at.y - up))
            })
            .collect()
    }
    fn paint_track(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        if self.places.len() < 2 || r.is_empty() {
            return;
        }
        let (p, s) = (&t.palette, t.spacing);
        let state = self.card.state();
        let blue = state.tint(glance_color(t, 0), t);
        let small = self.card.size() == GlanceSize::Small;
        let near = r.inflate(s.s3);
        let mut stand = self.stand(r);
        let reached = self.reached();
        let whole = reached as usize;
        if whole + 1 < stand.len() {
            // The last piece ends between two places.
            let (a, b) = (stand[whole], stand[whole + 1]);
            let k = reached - whole as f32;
            let between = |a: Point, b: Point| add(a, times(sub(b, a), k));
            stand.truncate(whole + 1);
            stand.push((between(a.0, b.0), between(a.1, b.1)));
        }
        let pen = if small {
            t.focus_width * 1.25
        } else {
            t.focus_width * 1.5
        };
        // From the back to the front, so that near walls cover far ones.
        let mut order: Vec<usize> = (0..stand.len() - 1).collect();
        let deep = |i: usize| stand[i].0.y + stand[i + 1].0.y;
        order.sort_by(|a, b| deep(*a).total_cmp(&deep(*b)));
        let dark = t.mode == ThemeMode::Dark;
        for i in order {
            let (a, b) = (stand[i], stand[i + 1]);
            // Light comes from the left, so each side of a fold has its own shade.
            let way = unit(sub(b.0, a.0));
            let shade = 0.5 + 0.5 * (way.y * 1.6).clamp(-1., 1.) * way.x.signum();
            let strong = if dark { 0.3 } else { 0.2 } + 0.26 * shade;
            wall(c, a, b, |down| {
                p.surface.mix(blue, strong * (0.18 + 0.82 * (1. - down)))
            });
            // The canvas already gives a single segment round ends. Drawing
            // each top edge as a closed outline sent 22 points for every two.
            if c.browser_draws() {
                c.draw_line(a.1, b.1, pen, blue);
            } else {
                stroke(c, &[a.1, b.1], (pen, true), blue, near);
            }
        }
        let ring = |c: &mut Canvas<'_>, at: Point, size: f32, full: bool| {
            c.fill_circle(at, size + t.focus_width, p.surface);
            c.fill_circle(at, size, blue);
            if !full {
                c.fill_circle(at, size - t.focus_width * 0.9, p.surface);
            }
        };
        let dot = if small { s.s1 } else { s.s1 + s.s0_5 * 0.5 };
        let looked = self.scrub.at.filter(|i| *i < stand.len());
        let (start, end) = (stand[0].1, stand[stand.len() - 1].1);
        if length(sub(start, end)) > dot * 2.5 {
            ring(c, start, dot, false);
        }
        ring(c, end, dot, looked.is_none());
        if let Some(i) = looked {
            let (foot, top) = stand[i];
            c.fill_circle(foot, s.s0_5, p.text);
            c.draw_line(foot, top, t.input_border_width(), p.text);
            c.fill_circle(top, s.s1_5 + t.focus_width, p.surface);
            c.fill_circle(top, s.s1_5, p.text);
        }
    }
    /// Where the heights are drawn inside their part of the card.
    fn profile_points(&self, r: Rect) -> Vec<Point> {
        let (low, high) = self.range();
        let lift = r.height * 0.82 / (high - low).max(FLAT);
        let step = r.width / (PLACES - 1) as f32;
        let point = |(i, p): (usize, &(Point, f32))| {
            let y = r.bottom() - r.height * 0.14 - (p.1 - low) * lift;
            Point::new(r.x + step * i as f32, y)
        };
        self.places.iter().enumerate().map(point).collect()
    }
    fn paint_profile(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        if self.places.len() < 2 || r.height < t.spacing.s4 {
            return;
        }
        let p = &t.palette;
        let state = self.card.state();
        let blue = state.tint(glance_color(t, 0), t);
        let points = self.profile_points(r);
        area(c, &points, r.bottom(), blue);
        let near = r.inflate(t.spacing.s1);
        stroke(c, &points, (t.focus_width, true), blue, near);
        if let Some(at) = self.scrub.at.and_then(|i| points.get(i)) {
            let foot = Point::new(at.x, r.bottom());
            c.draw_line(foot, *at, t.input_border_width(), p.text);
            c.fill_circle(*at, t.spacing.s1_5, p.surface);
            c.fill_circle(*at, t.spacing.s1, p.text);
        }
        self.scrub.paint_focus(c, self.id, ctx);
    }
    fn paint_facts(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (a, s) = (t.type_scale, t.spacing);
        let shown = self.card.arrival();
        let ink = self.card.state().ink(t).with_opacity(shown);
        let quiet = t.palette.muted.with_opacity(shown);
        let row = font::line_height(a.meta);
        let (regular, bold) = (FontWeight::Regular, FontWeight::SemiBold);
        if self.card.size() == GlanceSize::Medium {
            for (i, (name, value)) in self.facts.iter().take(2).enumerate() {
                let y = r.bottom() - row * (2 - i) as f32 - s.s0_5 * (1 - i) as f32;
                let at = Rect::new(r.x, y, r.width, row);
                line_label(c, at, name, a.meta, regular, quiet, false);
                let used = font::measure_text(name, a.meta, regular).width + s.s1_5;
                let at = Rect::new(at.x + used, y, (at.width - used).max(0.), row);
                line_label(c, at, value, a.meta, bold, ink, false);
            }
            return;
        }
        let count = self.facts.len().clamp(1, 3);
        for (i, (name, value)) in self.facts.iter().take(3).enumerate() {
            let wide = r.width / count as f32;
            let at = Rect::new(r.x + wide * i as f32, r.y, wide - s.s2, row);
            line_label(c, at, name, a.meta, regular, quiet, false);
            let at = Rect::new(at.x, at.bottom(), at.width, r.bottom() - at.bottom());
            line_label(c, at, value, a.copy_lg, bold, ink, false);
        }
    }
    fn place_text(&self, i: usize) -> String {
        let height = self.places.get(i).map_or(0., |p| p.1);
        (self.format)(self.far(i), height)
    }
}

/// An upright wall between two places, each with its foot and its top. `ink` is its color on the way
/// down from 0 to 1.
///
/// It is put together of columns one point wide, whose upper edge the line of the track covers. Each
/// is one small picture drawn out, so a track of a hundred walls stays a few hundred pieces.
fn wall(c: &mut Canvas<'_>, a: (Point, Point), b: (Point, Point), ink: impl Fn(f32) -> Color) {
    const ROWS: u32 = 32;
    let (a, b) = if a.0.x <= b.0.x { (a, b) } else { (b, a) };
    let scale = c.scale_factor().max(1.);
    let snap = |x: f32| (x * scale).round() / scale;
    let (from, to) = (snap(a.0.x), snap(b.0.x));
    // Seen from its end, a wall is only its upper edge.
    let count = ((to - from) * scale / scale.round()).ceil();
    if count < 1. {
        return;
    }
    // Steps of the color that nobody can tell apart share a picture.
    let ends = [ink(0.), ink(1.)].map(|c| [c.r, c.g, c.b].map(|v| v / 2));
    let image = kept(("wall", ends), || {
        let rows = (0..ROWS).map(|y| ink((y as f32 + 0.5) / ROWS as f32));
        ImageData::new(1, ROWS, rows.flat_map(|c| [c.r, c.g, c.b, 255]).collect())
    });
    let Some(image) = image else { return };
    let edge = |i: f32| snap(from + (to - from) * i / count);
    for i in 0..count as usize {
        let (x, right) = (edge(i as f32), edge(i as f32 + 1.));
        let k = ((x + right) * 0.5 - a.0.x) / (b.0.x - a.0.x);
        let y = |a: Point, b: Point| a.y + (b.y - a.y) * k;
        let (top, foot) = (y(a.1, b.1), y(a.0, b.0));
        let column = Rect::new(x, top, right - x, foot - top);
        c.draw_shared_image(&image, column, column, CornerRadii::ZERO, 1.);
    }
}

impl Widget for TrackCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(bounds, ctx);
        let words = self.card.content(t);
        let line = font::line_height;
        let (picture, title, detail);
        let (mut facts, mut profile) = (Rect::ZERO, Rect::ZERO);
        match size {
            GlanceSize::Small => {
                let y = words.bottom() - line(a.meta);
                detail = Rect::new(words.x, y, words.width, line(a.meta));
                let y = y - line(a.heading);
                title = Rect::new(words.x, y, words.width, line(a.heading));
                picture = Rect::new(words.x, words.y, words.width, y - words.y - s.s2);
            }
            GlanceSize::Medium => {
                let width = (words.width * 0.42).round();
                title = Rect::new(words.x, words.y, width, line(a.display));
                detail = Rect::new(words.x, title.bottom(), width, line(a.copy));
                let tall = line(a.meta) * 2. + s.s0_5;
                facts = Rect::new(words.x, words.bottom() - tall, width, tall);
                let x = words.x + width + s.s2;
                picture = Rect::new(x, words.y, words.right() - x, words.height);
            }
            GlanceSize::Large => {
                title = Rect::new(words.x, words.y, words.width, line(a.display));
                detail = Rect::new(words.x, title.bottom(), words.width, line(a.copy));
                let tall = line(a.meta) + line(a.copy_lg);
                facts = Rect::new(words.x, words.bottom() - tall, words.width, tall);
                let tall = t.control_heights.touch + s.s2;
                let y = facts.y - s.s4 - tall;
                profile = Rect::new(words.x, y, words.width, tall);
                let top = detail.bottom() + s.s1;
                picture = Rect::new(words.x, top, words.width, y - s.s4 - top);
            }
        }
        for (key, place) in [
            (PICTURE, picture),
            (TITLE, title),
            (DETAIL, detail),
            (FACTS, facts),
            (PROFILE, profile),
        ] {
            self.card.part(key, place, ctx);
        }
        let state = self.card.state();
        self.scrub.place(profile, self.places.len());
        let mut said = vec![self.headline.0.as_str(), self.headline.1.as_str()];
        let facts: Vec<_> = self.facts.iter().map(|(n, v)| format!("{n} {v}")).collect();
        said.extend(facts.iter().map(String::as_str));
        if !state.has_value() {
            said.clear();
        }
        said.extend(state.words());
        let mut children = Vec::new();
        if !self.scrub.area.is_empty() {
            let what = (self.profile_name.as_str(), self.places.len());
            let node = self.scrub.node(self.id, what, |i| self.place_text(i), t);
            children.push(node);
        }
        let p = &t.palette;
        LayoutNode::new(self.id, &self.title, WidgetRole::Surface, bounds)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(spoken([self.title.as_str()]))
                    .described(spoken(said)),
            )
            .with_contrast(p.muted, p.surface, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, a) = (&t.palette, t.type_scale);
        let state = self.card.state();
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        self.paint_track(c, self.card.drawn(PICTURE), t);
        let small = self.card.size() == GlanceSize::Small;
        let title = self.card.drawn(TITLE);
        let bold = FontWeight::SemiBold;
        let number = if state.has_value() {
            self.headline.0.as_str()
        } else {
            "\u{2013}"
        };
        let largest = if small { a.heading } else { a.display };
        let tall = fitted(number, [largest, a.heading, a.copy_lg], bold, title.width);
        line_label(c, title, number, tall, bold, state.ink(t), false);
        let detail = self.card.drawn(DETAIL);
        let low = if small { a.meta } else { a.copy };
        self.card
            .paint_detail(c, detail, &self.headline.1, low, p.muted, t);
        if state.has_value() {
            let facts = self.card.drawn(FACTS);
            if !facts.is_empty() {
                self.paint_facts(c, facts, t);
            }
        }
        let profile = self.card.drawn(PROFILE);
        self.paint_profile(c, profile, ctx);
        if let Some(i) = self.scrub.at {
            let x = profile.x + profile.width * i as f32 / (PLACES - 1) as f32;
            let r = self.card.bounds();
            // Above the heights, where it covers no part of the line.
            let y = profile.y - font::line_height(a.meta) - t.spacing.s1;
            let r = r.inflate(-t.spacing.s2);
            reading::bubble(c, r, y, x, &self.place_text(i), t);
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.shown.is_moving()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = e {
            if !self.wants_tick() {
                return EventResponse::IGNORED;
            }
            self.card.advance(*dt_ms, &ctx.theme.motion);
            self.shown.advance(*dt_ms, &ctx.theme.motion);
            return EventResponse {
                needs_repaint: true,
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        let (r, count) = (self.scrub.area, self.places.len());
        let last = count.saturating_sub(1);
        let hit = |x: f32| {
            let part = ((x - r.x) / r.width.max(1.)).clamp(0., 1.);
            (count > 0).then_some((part * last as f32).round() as usize)
        };
        self.scrub.event(e, ctx.is_focused(self.id), count, hit)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        self.scrub.action((self.id, id), action, self.places.len())
    }
}
