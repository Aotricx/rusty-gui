//! Turn by turn directions with a drawn map.
use super::{
    line::*,
    street_map::{MapView, Names, StreetMap, paint_map, road_color},
    *,
};
use crate::{AccessAction, LivePoliteness, untrusted::display_text, widgets::line_label};
use std::f32::consts::{FRAC_PI_2, PI};

/// What to do at a point of the route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum RouteTurn {
    /// Go on.
    Straight,
    /// Bear left.
    SlightLeft,
    /// Turn left.
    Left,
    /// Turn back to the left.
    SharpLeft,
    /// Bear right.
    SlightRight,
    /// Turn right.
    Right,
    /// Turn back to the right.
    SharpRight,
    /// Turn around.
    Around,
    /// The end of the route.
    Arrive,
}

/// Draws the sign for a turn in the middle of `rect`.
pub fn draw_turn(c: &mut Canvas<'_>, rect: Rect, turn: RouteTurn, color: Color) {
    let scale = rect.width.min(rect.height) / 24.;
    if scale <= 0. {
        return;
    }
    let at = |x: f32, y: f32| {
        Point::new(
            rect.center().x + (x - 12.) * scale,
            rect.center().y + (y - 12.) * scale,
        )
    };
    let pen = 2.6 * scale;
    let bend = |points: Vec<Point>, radius: f32| Line::new(points).rounded(radius * scale);
    let line = match turn {
        RouteTurn::Arrive => {
            c.fill_circle(rect.center(), 7.5 * scale, color.with_opacity(0.3));
            c.fill_circle(rect.center(), 4. * scale, color);
            return;
        }
        RouteTurn::Straight => bend(vec![at(12., 20.), at(12., 4.5)], 0.),
        RouteTurn::Around => bend(
            vec![at(16.5, 20.), at(16.5, 5.), at(7.5, 5.), at(7.5, 17.)],
            4.5,
        ),
        _ => {
            let angle = match turn {
                RouteTurn::SlightRight => 0.7,
                RouteTurn::Right => FRAC_PI_2,
                RouteTurn::SharpRight => 2.35,
                RouteTurn::SlightLeft => -0.7,
                RouteTurn::Left => -FRAC_PI_2,
                _ => -2.35,
            };
            let way = toward(angle);
            let x = 12. - way.x * 5.;
            let corner = if turn == RouteTurn::SharpLeft || turn == RouteTurn::SharpRight {
                6.
            } else {
                10.
            };
            let tip = add(at(x, corner), times(way, 11. * scale));
            bend(vec![at(x, 20.), at(x, corner), tip], 3.5)
        }
    };
    let (tip, way) = line.place(line.length());
    let end = line.points.last().copied().unwrap_or(tip);
    c.fill_polygon(&ribbon(&line.points, pen, true), color);
    let wing = |a: f32| add(end, times(rotated(way, a), 5.4 * scale));
    c.fill_polygon(&ribbon(&[wing(PI * 0.76), end], pen, true), color);
    c.fill_polygon(&ribbon(&[wing(-PI * 0.76), end], pen, true), color);
}

/// One instruction of a [`Navigation`].
#[derive(Clone, Debug)]
pub struct RouteStep {
    point: usize,
    turn: RouteTurn,
    text: String,
    street: String,
}
impl RouteStep {
    /// Something to do at the route's point number `point`, such as "Turn right".
    pub fn new(point: usize, turn: RouteTurn, text: impl Into<String>) -> Self {
        Self {
            point,
            turn,
            text: text.into(),
            street: String::new(),
        }
    }
    /// The street it leads to, or the name of the destination.
    #[must_use]
    pub fn with_street(mut self, name: impl Into<String>) -> Self {
        self.street = name.into();
        self
    }
}

const PICTURE: usize = 0;
const SIGN: usize = 1;
const NUMBER: usize = 2;
const FIRST: usize = 3;
const SECOND: usize = 4;
const STREET: usize = 5;
const COMPASS: &str = "compass";

/// Turn by turn directions: a map drawn from the app's streets, the route behind and ahead, the
/// next turn, and in the large size the steps to choose from and a compass.
///
/// The position glides from one fix to the next. Pressing a step shows its place on the map, and
/// pressing it again, or Escape, goes back to the position.
pub struct Navigation {
    card: GlanceCard,
    strip: ActionStrip,
    title: String,
    map: StreetMap,
    route: Line,
    steps: Vec<RouteStep>,
    summary: (String, String),
    speed: Option<(String, String)>,
    format: Box<dyn Fn(f32) -> String>,
    names: Names,
    words: (String, String),
    scale: f32,
    pace: f32,
    heading_up: bool,
    going: Glide,
    zoom: f32,
    turn: f32,
    /// From the position to what the map shows.
    away: Point,
    preview: Option<usize>,
    chosen: Option<Option<usize>>,
    rows: Vec<(usize, Rect)>,
    compass: Rect,
    live: WidgetId,
    laid: bool,
}
impl Navigation {
    /// Directions along `route`, in the meters of the map.
    pub fn new(map: StreetMap, route: impl IntoIterator<Item = Point>) -> Self {
        Self {
            card: GlanceCard::new(),
            strip: ActionStrip::new(),
            title: "Navigation".into(),
            map,
            route: Line::new(route),
            steps: Vec::new(),
            summary: Default::default(),
            speed: None,
            format: Box::new(|meters| {
                if meters < 1000. {
                    format!("{} m", (meters / 10.).round() * 10.)
                } else {
                    format!("{:.1} km", meters / 1000.)
                }
            }),
            names: Names::default(),
            words: (
                "Turn the map with the heading".into(),
                "Shown on the map".into(),
            ),
            scale: 0.66,
            pace: 1000.,
            heading_up: false,
            going: Glide::default(),
            zoom: 0.,
            turn: 0.,
            away: Point::ZERO,
            preview: None,
            chosen: None,
            rows: Vec::new(),
            compass: Rect::ZERO,
            live: WidgetId::next(),
            laid: false,
        }
    }
    /// Chooses one of the three layouts. Without this the rectangle decides.
    #[must_use]
    pub fn with_size(mut self, size: GlanceSize) -> Self {
        self.card.set_size(Some(size));
        self
    }
    /// Changes the layout. The same shapes move to their new places.
    pub fn set_size(&mut self, size: Option<GlanceSize>) {
        self.card.set_size(size);
    }
    /// Says whether the position is current, old, or not there yet.
    #[must_use]
    pub fn with_state(mut self, state: GlanceState) -> Self {
        self.card.set_state(state);
        self
    }
    /// Changes how far the position can be trusted.
    pub fn set_state(&mut self, state: GlanceState) {
        self.card.set_state(state);
    }
    /// The instructions in the order of the route.
    #[must_use]
    pub fn with_steps(mut self, steps: impl IntoIterator<Item = RouteStep>) -> Self {
        self.steps = steps.into_iter().collect();
        self
    }
    /// Two lines about the rest of the way, such as "8 min" and "1.9 km · 10:42".
    #[must_use]
    pub fn with_summary(mut self, title: impl Into<String>, detail: impl Into<String>) -> Self {
        self.set_summary(title, detail);
        self
    }
    /// Changes the two lines about the rest of the way.
    pub fn set_summary(&mut self, title: impl Into<String>, detail: impl Into<String>) {
        self.summary = (title.into(), detail.into());
    }
    /// The speed and its unit as they are shown, such as "26" and "km/h".
    #[must_use]
    pub fn with_speed(mut self, value: impl Into<String>, unit: impl Into<String>) -> Self {
        self.set_speed(Some((value.into(), unit.into())));
        self
    }
    /// Changes the speed, or takes it away.
    pub fn set_speed(&mut self, speed: Option<(String, String)>) {
        self.speed = speed;
    }
    /// How a distance in meters is written. The default is metric.
    #[must_use]
    pub fn with_distance_format(mut self, format: impl Fn(f32) -> String + 'static) -> Self {
        self.format = Box::new(format);
        self
    }
    /// The name of the card for screen readers.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    /// What screen readers say for the compass, and for a step that the map shows.
    #[must_use]
    pub fn with_control_names(
        mut self,
        compass: impl Into<String>,
        shown: impl Into<String>,
    ) -> Self {
        self.words = (compass.into(), shown.into());
        self
    }
    /// How many pixels a meter takes. The map goes out by itself to show a turn that is further
    /// away. The default is 0.66.
    #[must_use]
    pub fn with_scale(mut self, pixels_for_a_meter: f32) -> Self {
        self.scale = pixels_for_a_meter.clamp(0.001, 100.);
        self
    }
    /// How long it is from one position to the next, in milliseconds. The arrow takes this time
    /// for the way between them. The default is a second.
    #[must_use]
    pub fn with_fix_interval(mut self, ms: f32) -> Self {
        self.pace = ms.max(0.);
        self
    }
    /// Turns the map so that the way ahead is up, instead of north.
    #[must_use]
    pub fn with_heading_up(mut self, on: bool) -> Self {
        self.heading_up = on;
        self
    }
    /// Whether the map turns with the heading. The compass changes it.
    #[must_use]
    pub fn heading_up(&self) -> bool {
        self.heading_up
    }
    /// Starts at a distance along the route, in meters.
    #[must_use]
    pub fn with_progress(mut self, meters: f32) -> Self {
        self.going = Glide::at(self.inside(meters));
        self
    }
    /// Goes on to a distance along the route. The arrow glides there.
    pub fn set_progress(&mut self, meters: f32) {
        let to = self.inside(meters);
        if to != self.going.target() {
            self.going.go(to, self.pace);
        }
    }
    /// The distance along the route that was last set.
    #[must_use]
    pub fn progress(&self) -> f32 {
        self.going.target()
    }
    /// The length of the route in meters.
    #[must_use]
    pub fn route_length(&self) -> f32 {
        self.route.length()
    }
    /// The step whose place the map shows instead of the position.
    #[must_use]
    pub fn preview(&self) -> Option<usize> {
        self.preview
    }
    /// Shows the place of a step on the map, or the position again with `None`.
    pub fn set_preview(&mut self, step: Option<usize>) {
        self.preview = step.filter(|&i| i < self.steps.len());
    }
    /// The last choice in the list since the last call: a step, or `None` for the position.
    pub fn take_preview(&mut self) -> Option<Option<usize>> {
        self.chosen.take()
    }
    fn inside(&self, meters: f32) -> f32 {
        if meters.is_finite() {
            meters.clamp(0., self.route.length())
        } else {
            0.
        }
    }
    fn far(&self, step: usize) -> f32 {
        let point = self.steps.get(step).map_or(usize::MAX, |s| s.point);
        let at = self.route.at.get(point).copied();
        at.unwrap_or_else(|| self.route.length())
    }
    /// The step that comes next at the place that is drawn.
    fn next(&self) -> Option<usize> {
        let here = self.going.value() + 0.5;
        (0..self.steps.len()).find(|&i| self.far(i) > here)
    }
    /// The step to talk about: the next one, or the last one at the end.
    fn current(&self) -> Option<usize> {
        self.next().or_else(|| self.steps.len().checked_sub(1))
    }
    fn distance(&self, step: usize) -> String {
        if !self.card.state().has_value() {
            return "\u{2013}".into();
        }
        let left = self.far(step) - self.going.value();
        if left < 5. {
            // There is nothing left to count. What to do now says it all.
            self.steps[step].text.clone()
        } else {
            (self.format)(left)
        }
    }
    fn heading(&self) -> f32 {
        let line = self.route.rounded(12. / self.scale);
        let way = line.place(self.going.value()).1;
        way.x.atan2(-way.y)
    }
    fn anchor(&self, picture: Rect) -> Point {
        let (x, y) = match (self.card.size(), self.preview.is_some()) {
            (GlanceSize::Small, _) => (0.5, 0.64),
            (GlanceSize::Medium, _) => (0.6, 0.72),
            (GlanceSize::Large, false) => (0.7, 0.62),
            (GlanceSize::Large, true) => (0.7, 0.5),
        };
        Point::new(
            picture.x + picture.width * x,
            picture.y + picture.height * y,
        )
    }
    /// The scale that keeps the next turn in the picture.
    fn wanted_zoom(&self) -> f32 {
        let height = self.card.drawn(PICTURE).height.max(80.);
        let Some(next) = self.next().filter(|_| self.preview.is_none()) else {
            return self.scale;
        };
        let left = (self.far(next) - self.going.value()).max(1.);
        (height * 0.46 / left).clamp(self.scale * 0.45, self.scale)
    }
    fn wanted_away(&self) -> Point {
        self.preview.map_or(Point::ZERO, |i| {
            let line = self.route.rounded(12. / self.scale);
            sub(
                self.route.place(self.far(i)).0,
                line.place(self.going.value()).0,
            )
        })
    }
    fn wanted_turn(&self) -> f32 {
        if self.heading_up { -self.heading() } else { 0. }
    }
    fn is_settled(&self) -> bool {
        let zoom = self.wanted_zoom();
        (self.zoom - zoom).abs() < zoom * 0.002
            && length(sub(self.away, self.wanted_away())) * self.zoom < 0.2
            && turn_between(self.turn, self.wanted_turn()).abs() < 0.003
    }
    fn settle(&mut self) {
        self.zoom = self.wanted_zoom();
        self.away = self.wanted_away();
        self.turn = self.wanted_turn();
    }
    fn choose(&mut self, step: Option<usize>) {
        self.preview = step;
        self.chosen = Some(step);
    }
    fn view(&self, picture: Rect) -> MapView {
        let line = self.route.rounded(12. / self.scale);
        MapView {
            center: add(line.place(self.going.value()).0, self.away),
            anchor: self.anchor(picture),
            scale: self.zoom.max(1e-4),
            turn: self.turn,
            window: picture,
        }
    }
    fn paint_route(&self, c: &mut Canvas<'_>, picture: Rect, t: &Theme) {
        let (p, state) = (&t.palette, self.card.state());
        let blue = state.tint(glance_color(t, 0), t);
        let view = self.view(picture);
        let line = view.line(&self.route.rounded(12. / self.scale));
        let has = state.has_value();
        // Names stay out of the fade.
        let mut clear = picture.inflate(-t.spacing.s1_5);
        match self.card.size() {
            GlanceSize::Small => clear.height -= t.spacing.s6,
            GlanceSize::Medium => {
                clear.x += picture.width * 0.4;
                clear.width -= picture.width * 0.4;
            }
            GlanceSize::Large => {
                clear.x += picture.width * 0.58;
                clear.width -= picture.width * 0.58;
            }
        }
        let halo = t.spacing.s6 + t.spacing.s0_5;
        let here = line.place(self.going.value()).0;
        let names = (&self.names, clear, (here, if has { halo } else { 0. }));
        paint_map(c, &self.map, &view, names, &line.points, state, t);
        let here = self.going.value();
        let wide = if self.card.size() == GlanceSize::Small {
            t.spacing.s2
        } else {
            t.spacing.s2 + t.spacing.s0_5
        };
        let near = picture;
        let pale = p.surface.mix(blue, 0.32);
        let edge = t.focus_width * 2.;
        stroke(c, &line.points, (wide + edge, true), road_color(t), near);
        if has {
            stroke(c, &line.between(0., here), (wide, true), pale, near);
            stroke(
                c,
                &line.between(here, line.length()),
                (wide, true),
                blue,
                near,
            );
        } else {
            stroke(c, &line.points, (wide, true), pale, near);
        }
        let ring = |c: &mut Canvas<'_>, at: Point, r: f32| {
            c.fill_circle(at, r + t.focus_width, blue);
            c.fill_circle(at, r, p.surface);
        };
        // A white dot marks where the next thing happens, and a ring the end.
        for (i, step) in self.steps.iter().enumerate() {
            let at = view.show(self.route.place(self.far(i)).0);
            if step.turn == RouteTurn::Arrive {
                if has && length(sub(at, line.place(here).0)) < t.spacing.s4 {
                    continue;
                }
                ring(c, at, wide * 0.75);
                c.fill_circle(at, wide * 0.38, blue);
            } else if self.preview == Some(i) {
                ring(c, at, wide * 0.7);
            }
        }
        if !has {
            return;
        }
        let (at, way) = line.place(here);
        c.fill_circle(at, halo, blue.with_alpha(0.16));
        let arrow = |size: f32| {
            [(0., -1.05), (0.82, 0.86), (0., 0.44), (-0.82, 0.86)].map(|(x, y)| {
                let q = Point::new(x * size, y * size);
                add(at, rotated(q, way.x.atan2(-way.y)))
            })
        };
        let size = t.spacing.s4 - t.spacing.s0_5;
        // The white edge is the same shape drawn along its outline with a wide pen.
        let body = soft_shape(&arrow(size), t.spacing.s0_5);
        let mut around = body.clone();
        around.extend(body.first().copied());
        around.extend(body.get(1).copied());
        c.fill_polygon(&body, p.surface);
        c.fill_polygon(&ribbon(&around, t.focus_width * 2.8, true), p.surface);
        c.fill_polygon(&body, blue);
    }
    fn paint_compass(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.compass;
        let center = r.center();
        let radius = t.control_heights.sm * 0.5 + t.spacing.s0_5;
        let fill = if self.strip.pressed() == COMPASS {
            p.press
        } else if self.strip.hovered() == COMPASS {
            p.hover
        } else {
            p.surface
        };
        c.fill_circle(center, radius + t.border_width(), p.border_subtle);
        c.fill_circle(center, radius, p.surface);
        c.fill_circle(center, radius, fill);
        let place = |x: f32, y: f32| add(center, rotated(Point::new(x, y), self.turn));
        let (long, wide) = (radius * 0.62, radius * 0.27);
        c.fill_polygon(
            &[place(0., -long), place(wide, 0.), place(-wide, 0.)],
            self.card.state().tint(p.danger, t),
        );
        c.fill_polygon(
            &[place(0., long), place(wide, 0.), place(-wide, 0.)],
            p.muted.mix(p.surface, 0.4),
        );
        if self.strip.keyboard && ctx.is_focused(self.id()) && self.strip.focus == COMPASS {
            let ring = Rect::new(
                center.x - radius,
                center.y - radius,
                radius * 2.,
                radius * 2.,
            );
            let round = CornerRadii::all(radius);
            c.draw_focus_ring(ring, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn paint_rows(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a, p) = (t.spacing, t.type_scale, &t.palette);
        let blue = self.card.state().tint(glance_color(t, 0), t);
        let shown = self.card.arrival();
        let radius = s.s3 + s.s0_5;
        let middle = |r: &Rect| Point::new(r.x + s.s1 + radius, r.y + s.s1 + radius);
        for pair in self.rows.windows(2) {
            let (from, to) = (middle(&pair[0].1), middle(&pair[1].1));
            let gap = radius + s.s1;
            let line = Line::new([
                Point::new(from.x, from.y + gap),
                Point::new(to.x, to.y - gap),
            ]);
            dashes(
                c,
                &line,
                (t.input_border_width(), s.s0_5, s.s1),
                blue.with_opacity(0.6 * shown),
            );
        }
        for (n, (i, r)) in self.rows.iter().enumerate() {
            let step = &self.steps[*i];
            let key = step_key(*i);
            let corner = CornerRadii::all(t.radii.lg);
            let chosen = self.preview == Some(*i);
            if self.strip.pressed() == key {
                c.fill_rounded_rect(*r, corner, p.press);
            } else if self.strip.hovered() == key {
                c.fill_rounded_rect(*r, corner, p.hover);
            } else if chosen {
                c.fill_rounded_rect(*r, corner, p.surface.mix(blue, 0.12));
            }
            if self.strip.keyboard && ctx.is_focused(self.id()) && self.strip.focus == key {
                c.draw_focus_ring(*r, corner, t.focus_width, t.focus_offset, p.focus);
            }
            let at = middle(r);
            let sign = Rect::new(at.x - s.s2 - 1., at.y - s.s2 - 1., s.s4 + 2., s.s4 + 2.);
            // The sign of the next step itself is a part that moves between the sizes.
            if n > 0 {
                c.fill_circle(at, radius, blue.with_opacity(0.3 * shown));
                c.fill_circle(at, radius - t.input_border_width(), p.surface);
                draw_turn(c, sign, step.turn, blue.with_opacity(shown));
            }
            let x = r.x + s.s1 + radius * 2. + s.s2;
            let width = r.right() - x - s.s1;
            let row = |y: f32, size: f32| Rect::new(x, y, width, font::line_height(size));
            if n > 0 {
                let two = font::line_height(a.copy) + font::line_height(a.meta);
                let y = at.y - two * 0.5;
                let first = row(y, a.copy);
                let ink = self.card.state().ink(t).with_opacity(shown);
                line_label(c, first, &step.text, a.copy, FontWeight::Medium, ink, false);
                line_label(
                    c,
                    row(first.bottom(), a.meta),
                    &step.street,
                    a.meta,
                    FontWeight::Regular,
                    p.muted.with_opacity(shown),
                    false,
                );
            }
        }
    }
    fn description(&self) -> String {
        let mut parts = Vec::new();
        if let Some(i) = self.current().filter(|_| self.card.state().has_value()) {
            let step = &self.steps[i];
            parts.push(self.distance(i));
            parts.push(step.text.clone());
            parts.push(step.street.clone());
            parts.dedup();
        }
        parts.extend([self.summary.0.clone(), self.summary.1.clone()]);
        if let Some((value, unit)) = &self.speed {
            parts.push(format!("{value} {unit}"));
        }
        parts.extend(self.card.state().words().map(str::to_owned));
        parts.retain(|p| !p.is_empty());
        display_text(&parts.join(", ")).into_owned()
    }
    /// Splits the picture side in Large between the list and the map.
    fn place_rows(&mut self, area: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let radius = s.s3 + s.s0_5;
        self.rows.clear();
        let Some(mut first) = self.current() else {
            return;
        };
        let tall = font::line_height(a.heading)
            + font::line_height(a.copy)
            + font::line_height(a.meta)
            + s.s1 * 2.;
        let least = if ctx.compact {
            t.control_heights.touch
        } else {
            radius * 2. + s.s2
        };
        let gap = if ctx.compact { s.touch_gap } else { s.s2 };
        let fits = 1 + ((area.height - tall) / (least + gap)).floor().max(0.) as usize;
        // A chosen step further on brings those after it into the list.
        if let Some(i) = self.preview.filter(|&i| i >= first + fits) {
            first = i + 1 - fits;
        }
        let count = fits.min(self.steps.len() - first);
        let free = area.height - tall - (count.max(2) - 1) as f32 * least;
        let gap = (free / (count.max(2) - 1) as f32).clamp(gap, s.s8);
        let mut y = area.y;
        for n in 0..count {
            let h = if n == 0 { tall } else { least };
            self.rows
                .push((first + n, Rect::new(area.x, y, area.width, h)));
            y += h + gap;
        }
    }
}
fn step_key(i: usize) -> String {
    format!("step-{i}")
}

impl Widget for Navigation {
    fn id(&self) -> WidgetId {
        self.strip.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(bounds, ctx);
        let words = self.card.content(t);
        let places = self.card.places(t);
        self.rows.clear();
        self.compass = Rect::ZERO;
        self.strip.start();
        let line = font::line_height;
        let (mut picture, sign, number, first, second);
        let mut street = Rect::ZERO;
        match size {
            GlanceSize::Small => {
                let side = s.s5;
                let y = words.bottom() - line(a.meta) - line(a.heading);
                picture = places.picture;
                picture.height = y - picture.y - s.s1;
                sign = Rect::new(words.x, y + (line(a.heading) - side) * 0.5, side, side);
                let x = sign.right() + s.s1_5;
                number = Rect::new(x, y, words.right() - x, line(a.heading));
                first = Rect::new(words.x, number.bottom(), words.width, line(a.meta));
                second = Rect::ZERO;
            }
            GlanceSize::Medium => {
                let area = bounds.inset(Insets::all(GlanceCard::margin(t)));
                picture = Rect::new(
                    area.x + area.width * 0.34,
                    area.y,
                    area.width * 0.66,
                    area.height,
                );
                let side = s.s6 + s.s1;
                let width = (words.width * 0.5).round();
                let tall = line(a.display);
                sign = Rect::new(words.x, words.y + (tall - side) * 0.5, side, side);
                let x = sign.right() + s.s2;
                number = Rect::new(x, words.y, words.x + width - x, tall);
                first = Rect::new(words.x, number.bottom() + s.s1_5, width, line(a.copy));
                street = Rect::new(words.x, first.bottom(), width, line(a.copy));
                second = Rect::new(words.x, words.bottom() - line(a.meta), width, line(a.meta));
            }
            GlanceSize::Large => {
                picture = places.picture;
                let list = Rect::new(
                    picture.x + s.s1,
                    picture.y + s.s2,
                    (picture.width * 0.5).round() - s.s1,
                    picture.height - s.s2 * 2.,
                );
                self.place_rows(list, ctx);
                let row = self.rows.first().map_or(list, |r| r.1);
                let side = (s.s3 + s.s0_5) * 2.;
                sign = Rect::new(row.x + s.s1, row.y + s.s1, side, side);
                let x = sign.right() + s.s2;
                number = Rect::new(x, sign.y, row.right() - x - s.s1, line(a.heading));
                first = Rect::new(x, number.bottom(), number.width, line(a.copy));
                street = Rect::new(x, first.bottom(), number.width, line(a.meta));
                second = Rect::ZERO;
                let side = if ctx.compact {
                    t.control_heights.touch
                } else {
                    t.control_heights.md
                };
                self.compass =
                    Rect::new(picture.right() - side - s.s1, picture.y + s.s1, side, side);
            }
        }
        for (key, place) in [
            (PICTURE, picture),
            (SIGN, sign),
            (NUMBER, number),
            (FIRST, first),
            (SECOND, second),
            (STREET, street),
        ] {
            self.card.part(key, place, ctx);
        }
        for (i, r) in self.rows.clone() {
            let step = &self.steps[i];
            let on = self.preview == Some(i);
            let distance = self.distance(i);
            let mut name = vec![distance.as_str(), &step.text, &step.street];
            name.dedup();
            if on {
                name.push(&self.words.1);
            }
            name.retain(|n| !n.is_empty());
            let name = display_text(&name.join(", ")).into_owned();
            self.strip.add(&step_key(i), &name, r, None, on);
        }
        let name = self.words.0.clone();
        self.strip
            .add(COMPASS, &name, self.compass, None, self.heading_up);
        if !self.laid || t.motion.reduced {
            self.laid = true;
            self.settle();
        }
        let p = &t.palette;
        let mut node = LayoutNode::new(self.id(), &self.title, WidgetRole::Surface, bounds)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(display_text(&self.title))
                    .described(self.description()),
            )
            .with_contrast(p.muted, p.surface, false);
        let mut children = self.strip.nodes();
        // Said by itself when the next step changes, and not with every meter.
        let step = self.current().filter(|_| size != GlanceSize::Large);
        if let Some(step) = step.and_then(|i| self.steps.get(i)) {
            let said = [step.text.as_str(), step.street.as_str()];
            let said = said.map(|s| display_text(s).into_owned());
            let said = said.join(" ").trim().to_owned();
            if !said.is_empty() {
                children.push(
                    LayoutNode::new(self.live, &said, WidgetRole::Text, first).with_semantics(
                        Semantics::new(AccessRole::StaticText)
                            .named(&said)
                            .live(LivePoliteness::Polite),
                    ),
                );
            }
        }
        node = node.with_children(children);
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a, p) = (t.spacing, t.type_scale, &t.palette);
        let state = self.card.state();
        let size = self.card.size();
        self.card.paint_card(c, t);
        let picture = self.card.drawn(PICTURE);
        // The way goes on behind the edge, so it does not stop there with a hard line.
        let end = GlanceFade::new(GlanceEdge::Right, 0., s.s6);
        let fade = match size {
            GlanceSize::Small => GlanceFade::new(GlanceEdge::Bottom, 0., s.s6),
            GlanceSize::Medium => {
                GlanceFade::new(GlanceEdge::Left, picture.width * 0.12, picture.width * 0.52)
            }
            GlanceSize::Large => {
                GlanceFade::new(GlanceEdge::Left, picture.width * 0.44, picture.width * 0.7)
            }
        };
        self.card
            .paint_picture(c, picture, [fade, end], t, |c, r| self.paint_route(c, r, t));
        let blue = state.tint(glance_color(t, 0), t);
        let shown = self.card.arrival();
        if size == GlanceSize::Large {
            self.paint_rows(c, ctx);
            self.paint_compass(c, ctx);
            let places = self.card.places(t);
            let summary = (self.summary.0.as_str(), self.summary.1.as_str());
            self.card
                .paint_words(c, (places.title, places.detail), summary, t);
            if let Some((value, unit)) = self.speed.as_ref().filter(|_| state.has_value()) {
                for (row, text, size, weight, ink) in [
                    (
                        places.title,
                        value,
                        a.heading,
                        FontWeight::SemiBold,
                        state.ink(t),
                    ),
                    (places.detail, unit, a.copy, FontWeight::Regular, p.muted),
                ] {
                    let wide = font::measure_text(text, size, weight).width.ceil() + 1.;
                    let rest = places.rest;
                    let wide = wide.min(rest.width);
                    let row = Rect::new(rest.right() - wide, row.y, wide, row.height);
                    line_label(c, row, text, size, weight, ink, false);
                }
            }
        }
        let Some(i) = self.current() else {
            return;
        };
        // In the list the first row may be another step while one is being looked at.
        let i = self.rows.first().map_or(i, |r| r.0);
        let step = &self.steps[i];
        let sign = self.card.drawn(SIGN);
        c.fill_circle(sign.center(), sign.width * 0.5, blue);
        let inner = sign.inflate(-sign.width * 0.17);
        let on = if state.is_live() {
            on_color(blue, t)
        } else {
            p.surface
        };
        draw_turn(c, inner, step.turn, on);
        let number = self.card.drawn(NUMBER);
        let tall = if size == GlanceSize::Medium {
            a.display
        } else {
            a.heading
        };
        let distance = self.distance(i);
        let bold = FontWeight::SemiBold;
        line_label(c, number, &distance, tall, bold, state.ink(t), false);
        let first = self.card.drawn(FIRST);
        match size {
            GlanceSize::Small => {
                let words = if step.street.is_empty() {
                    &step.text
                } else {
                    &step.street
                };
                self.card.paint_detail(c, first, words, a.meta, p.muted, t);
            }
            GlanceSize::Medium => {
                let (one, other) = if distance == step.text {
                    (&step.street, "")
                } else {
                    (&step.text, step.street.as_str())
                };
                let ink = state.ink(t);
                line_label(c, first, one, a.copy, FontWeight::Medium, ink, false);
                let street = self.card.drawn(STREET);
                line_label(
                    c,
                    street,
                    other,
                    a.copy,
                    FontWeight::Regular,
                    p.muted,
                    false,
                );
                let summary = [self.summary.0.as_str(), self.summary.1.as_str()];
                let summary = summary.join("  ·  ");
                let second = self.card.drawn(SECOND);
                self.card
                    .paint_detail(c, second, &summary, a.meta, p.muted.with_opacity(shown), t);
            }
            GlanceSize::Large => {
                let mut street = self.card.drawn(STREET);
                if distance == step.text {
                    street.y = first.y;
                } else {
                    let ink = state.ink(t);
                    line_label(c, first, &step.text, a.copy, FontWeight::Medium, ink, false);
                }
                let regular = FontWeight::Regular;
                line_label(c, street, &step.street, a.meta, regular, p.muted, false);
            }
        }
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.going.is_moving() || (self.laid && !self.is_settled())
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = e {
            if !self.wants_tick() {
                return EventResponse::IGNORED;
            }
            let motion = &ctx.theme.motion;
            self.card.advance(*dt_ms, motion);
            self.going.advance(*dt_ms, motion);
            let left = lag(*dt_ms, motion);
            self.zoom += (self.wanted_zoom() - self.zoom) * (1. - left);
            let wanted = self.wanted_away();
            self.away = add(wanted, times(sub(self.away, wanted), left));
            self.turn += turn_between(self.turn, self.wanted_turn()) * (1. - left);
            if self.is_settled() {
                self.settle();
            }
            if self
                .preview
                .is_some_and(|i| self.next().is_none_or(|n| i < n))
            {
                // The place being looked at is behind.
                self.choose(None);
            }
            return EventResponse {
                needs_repaint: true,
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        if let Event::KeyDown {
            key: Key::Escape, ..
        } = e
        {
            if ctx.is_focused(self.id()) && self.preview.is_some() {
                self.choose(None);
                return EventResponse {
                    request_tick: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        if let Event::KeyDown {
            key: key @ (Key::ArrowDown | Key::ArrowUp),
            ..
        } = e
        {
            if ctx.is_focused(self.id()) && !self.rows.is_empty() {
                let first = self.current().unwrap_or(0);
                let last = self.steps.len() - 1;
                let to = match (self.preview, *key) {
                    (None, Key::ArrowDown) => Some(first),
                    (None, _) => None,
                    (Some(i), Key::ArrowDown) => Some((i + 1).min(last)),
                    (Some(i), _) => i.checked_sub(1).filter(|&i| i >= first),
                };
                self.choose(to);
                self.strip.keyboard = true;
                self.strip.focus = to.map_or_else(|| step_key(first), step_key);
                return EventResponse {
                    request_tick: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        let mut result = self.strip.handle_event(e, ctx);
        if let Some(key) = self.strip.take_action() {
            self.act(&key);
            result.request_tick = true;
        }
        result
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if matches!(action, AccessAction::Press | AccessAction::Focus) {
            if let Some(key) = self.strip.key_of(id) {
                self.strip.focus.clone_from(&key);
                self.strip.keyboard = true;
                if *action == AccessAction::Press {
                    self.act(&key);
                }
                return EventResponse {
                    request_focus: true,
                    request_tick: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
}
impl Navigation {
    fn act(&mut self, key: &str) {
        if key == COMPASS {
            self.heading_up = !self.heading_up;
        } else if let Some(i) = self.rows.iter().map(|r| r.0).find(|i| step_key(*i) == key) {
            self.choose(if self.preview == Some(i) {
                None
            } else {
                Some(i)
            });
        }
    }
}
/// White or black, whichever is easier to see on `fill`.
pub(super) fn on_color(fill: Color, t: &Theme) -> Color {
    let (a, b) = (t.palette.surface, t.palette.text);
    if a.contrast_ratio(fill) >= 3. || a.contrast_ratio(fill) >= b.contrast_ratio(fill) {
        a
    } else {
        b
    }
}
