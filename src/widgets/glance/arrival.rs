//! Something on its way to you: a parcel, a meal or a ride.
use super::{
    line::*,
    navigation::on_color,
    street_map::{MapView, Names, StreetMap, paint_map, road_color},
    *,
};
use crate::{AccessAction, LivePoliteness};

/// What comes, as it is drawn on the map from above.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum ArrivalVehicle {
    /// A car, for a ride.
    #[default]
    Car,
    /// A van, for a parcel.
    Van,
    /// A dot, for a bicycle, a person on foot or anything else.
    Other,
}

const PICTURE: usize = 0;
const TITLE: usize = 1;
const DETAIL: usize = 2;
const STAGES: usize = 3;
const PERSON: usize = 4;
/// The names of the buttons inside the card.
const KEYS: [&str; 2] = ["first", "second"];
/// The closest the map comes, in pixels for a meter.
const CLOSEST: f32 = 0.62;
/// The farthest it goes. Beyond this streets are too small to make out, and the way runs out of
/// the picture until the door is near enough.
const FARTHEST: f32 = 0.19;

/// Something on its way to you: when it is there, where it is now, and who brings it.
///
/// The map always holds what comes and your door, and moves closer as the way gets shorter.
pub struct ArrivalCard {
    card: GlanceCard,
    strip: ActionStrip,
    title: String,
    map: StreetMap,
    route: Line,
    names: Names,
    vehicle: ArrivalVehicle,
    going: Glide,
    headline: (String, String),
    stages: Vec<String>,
    stage: usize,
    person: Option<(String, String)>,
    actions: Vec<(IconName, String)>,
    pressed: Option<usize>,
    places: [Rect; 2],
    live: WidgetId,
}
impl ArrivalCard {
    /// A way over `map` to your door, in the meters of the map.
    pub fn new(map: StreetMap, route: impl IntoIterator<Item = Point>) -> Self {
        Self {
            card: GlanceCard::new(),
            strip: ActionStrip::new(),
            title: "On its way".into(),
            map,
            route: Line::new(route).rounded(16.),
            names: Names::default(),
            vehicle: ArrivalVehicle::default(),
            going: Glide::default(),
            headline: Default::default(),
            stages: Vec::new(),
            stage: 0,
            person: None,
            actions: Vec::new(),
            pressed: None,
            places: [Rect::ZERO; 2],
            live: WidgetId::next(),
        }
    }
    glance_accessors!();
    /// The name of the card for screen readers, such as "Parcel from Acme".
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    /// What is drawn on the way.
    #[must_use]
    pub fn with_vehicle(mut self, vehicle: ArrivalVehicle) -> Self {
        self.vehicle = vehicle;
        self
    }
    /// The time until it is there and a few words, such as "8 min" and "at 10:42".
    #[must_use]
    pub fn with_headline(mut self, time: impl Into<String>, words: impl Into<String>) -> Self {
        self.set_headline(time, words);
        self
    }
    /// Changes the time until it is there.
    pub fn set_headline(&mut self, time: impl Into<String>, words: impl Into<String>) {
        self.headline = (time.into(), words.into());
    }
    /// The stages from the order to your door, in short words, and which one it is in now.
    /// Two to four fit.
    #[must_use]
    pub fn with_stages<S: Into<String>>(
        mut self,
        stages: impl IntoIterator<Item = S>,
        now: usize,
    ) -> Self {
        self.stages = stages.into_iter().map(Into::into).collect();
        self.set_stage(now);
        self
    }
    /// Goes to a stage. Screen readers hear its name.
    pub fn set_stage(&mut self, now: usize) {
        self.stage = now.min(self.stages.len().saturating_sub(1));
    }
    /// The stage it is in.
    #[must_use]
    pub fn stage(&self) -> usize {
        self.stage
    }
    /// Who brings it and how to know them, such as a name and a plate. The large size shows it.
    #[must_use]
    pub fn with_person(mut self, name: impl Into<String>, about: impl Into<String>) -> Self {
        self.person = Some((name.into(), about.into()));
        self
    }
    /// Up to two buttons of the large size, each with a symbol and its name.
    #[must_use]
    pub fn with_actions<S: Into<String>>(
        mut self,
        actions: impl IntoIterator<Item = (IconName, S)>,
    ) -> Self {
        self.actions = actions
            .into_iter()
            .take(KEYS.len())
            .map(|(icon, name)| (icon, name.into()))
            .collect();
        self
    }
    /// The number of the button that was pressed, once.
    pub fn take_action(&mut self) -> Option<usize> {
        self.pressed.take()
    }
    /// How far it is along the route at the start, in meters.
    #[must_use]
    pub fn with_progress(mut self, meters: f32) -> Self {
        self.going = Glide::at(self.inside(meters));
        self
    }
    /// How far it is along the route, in meters. It drives there in a second.
    pub fn set_progress(&mut self, meters: f32) {
        let to = self.inside(meters);
        if to != self.going.target() {
            self.going.go(to, 1000.);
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
    fn inside(&self, meters: f32) -> f32 {
        if meters.is_finite() {
            meters.clamp(0., self.route.length())
        } else {
            0.
        }
    }
    fn press(&mut self, key: &str) {
        self.pressed = KEYS.iter().position(|k| *k == key);
    }
    /// The part of the picture that no words and no fade cover.
    fn clear(&self, picture: Rect, t: &Theme) -> Rect {
        let small = self.card.size() == GlanceSize::Small;
        let edge = if small {
            t.spacing.s5
        } else {
            t.spacing.s6 + t.spacing.s1
        };
        let (left, below) = match self.card.size() {
            GlanceSize::Small => (0., 0.12),
            GlanceSize::Medium => (0.27, 0.),
            GlanceSize::Large => (0., 0.12),
        };
        let left = picture.width * left;
        Rect::new(
            picture.x + left + edge,
            picture.y + edge,
            (picture.width - left - edge * 2.).max(1.),
            (picture.height * (1. - below) - edge * 2.).max(1.),
        )
    }
    /// Holds the way that is left, and comes closer as it gets shorter.
    fn view(&self, picture: Rect, t: &Theme) -> MapView {
        let clear = self.clear(picture, t);
        let left = self
            .route
            .between(self.going.value(), self.route.length().max(1e-3));
        let first = left.first().copied().unwrap_or(Point::ZERO);
        let (mut low, mut high) = (first, first);
        for p in &left {
            low = Point::new(low.x.min(p.x), low.y.min(p.y));
            high = Point::new(high.x.max(p.x), high.y.max(p.y));
        }
        let room = sub(high, low);
        let scale = (clear.width / room.x.max(1.))
            .min(clear.height / room.y.max(1.))
            .clamp(FARTHEST, CLOSEST);
        // Of a way that is too long, the end with the vehicle is shown.
        let middle = times(add(low, high), 0.5);
        let half = Point::new(clear.width * 0.5 / scale, clear.height * 0.5 / scale);
        let near = |v: f32, at: f32, half: f32| v.clamp(at - half, at + half);
        let center = Point::new(
            near(middle.x, first.x, half.x),
            near(middle.y, first.y, half.y),
        );
        MapView {
            center,
            anchor: clear.center(),
            scale,
            turn: 0.,
            window: picture,
        }
    }
    fn paint_way(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let s = t.spacing;
        let state = self.card.state();
        let has = state.has_value();
        let blue = state.tint(glance_color(t, 0), t);
        let small = self.card.size() == GlanceSize::Small;
        let view = self.view(r, t);
        let line = view.line(&self.route);
        let clear = self.clear(r, t);
        let door = line.points.last().copied().unwrap_or(r.center());
        let going = self.going.value();
        let (here, ahead) = line.place(going);
        let halo = if small { s.s4 } else { s.s5 + s.s0_5 };
        let names = (&self.names, clear, (here, halo));
        paint_map(c, &self.map, &view, names, &line.points, state, t);
        let wide = if small { s.s1_5 } else { s.s2 };
        let pale = p.surface.mix(blue, 0.32);
        let edge = t.focus_width * 2.;
        stroke(c, &line.points, (wide + edge, true), road_color(t), r);
        stroke(c, &line.points, (wide, true), pale, r);
        if has {
            let rest = line.between(going, line.length());
            stroke(c, &rest, (wide, true), blue, r);
        }
        // Your door.
        let side = if small { s.s3 } else { s.s4 };
        let round = side * 0.5 + if small { s.s1 } else { s.s1 + s.s0_5 };
        c.fill_circle(door, round + t.focus_width, p.surface);
        c.fill_circle(door, round, if has { p.text } else { p.muted });
        let at = Rect::new(door.x - side * 0.5, door.y - side * 0.5, side, side);
        draw_icon(c, at, IconName::Home, t.input_border_width(), p.surface);
        // At the door the vehicle would cover it, and there is nothing left to follow.
        let near = length(sub(door, here));
        if has && near > round {
            let shown = ((near - round) / s.s4).min(1.);
            c.fill_circle(here, halo * shown, blue.with_alpha(0.16));
            let size = if small { 0.76 } else { 1. } * shown;
            paint_vehicle(c, self.vehicle, (here, ahead), size, blue, t);
        }
    }
    fn paint_stages(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let count = self.stages.len();
        if count == 0 || r.is_empty() {
            return;
        }
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let state = self.card.state();
        let shown = self.card.arrival();
        let blue = state.tint(glance_color(t, 0), t);
        let gap = s.s1;
        let wide = (r.width - gap * (count - 1) as f32) / count as f32;
        let pen = s.s1;
        let track = p
            .surface
            .mix(p.text, if t.mode == ThemeMode::Dark { 0.2 } else { 0.13 });
        let done = self.going.value() / self.route.length().max(1.);
        let mut r = r;
        let named = self.card.size() == GlanceSize::Large;
        if !named {
            let row = Rect::new(r.x, r.y, r.width, font::line_height(a.meta));
            let name = self.stages.get(self.stage).map_or("", String::as_str);
            let ink = state.ink(t).with_opacity(shown);
            if state.has_value() {
                line_label(c, row, name, a.meta, FontWeight::SemiBold, ink, false);
            }
            r.y = r.bottom() - pen;
        }
        for (i, name) in self.stages.iter().enumerate() {
            let x = r.x + (wide + gap) * i as f32;
            let bar = Rect::new(x, r.y, wide, pen);
            let round = CornerRadii::all(pen * 0.5);
            c.fill_rounded_rect(bar, round, track);
            let part = match i.cmp(&self.stage) {
                std::cmp::Ordering::Less => 1.,
                std::cmp::Ordering::Equal if i + 1 == count => 1.,
                std::cmp::Ordering::Equal => done.clamp(0.12, 1.),
                std::cmp::Ordering::Greater => 0.,
            };
            if part > 0. && state.has_value() {
                let fill = Rect::new(x, r.y, (wide * part).max(pen), pen);
                c.fill_rounded_rect(fill, round, blue);
            }
            let row = Rect::new(x, r.y + pen + s.s1_5, wide, font::line_height(a.meta));
            if !named {
                continue;
            }
            let now = i == self.stage && state.has_value();
            let (weight, ink) = if now {
                (FontWeight::SemiBold, state.ink(t))
            } else {
                (FontWeight::Regular, p.muted)
            };
            line_label(c, row, name, a.meta, weight, ink.with_opacity(shown), false);
        }
    }
    fn paint_person(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let shown = self.card.arrival();
        let Some((name, about)) = self.person.as_ref().filter(|_| !r.is_empty()) else {
            return;
        };
        let side = t.control_heights.lg.min(r.height);
        let blue = self.card.state().tint(glance_color(t, 0), t);
        let fill = p.surface.mix(blue, 0.16);
        let round = Point::new(r.x + side * 0.5, r.center().y);
        c.fill_circle(round, side * 0.5, fill.with_opacity(shown));
        let first: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
        let at = Rect::new(r.x, round.y - side * 0.5, side, side);
        let bold = FontWeight::SemiBold;
        let ink = p.text.with_opacity(shown);
        line_label(c, at, &first, a.copy_lg, bold, ink, true);
        let x = r.x + side + s.s3;
        let end = if self.places[0].is_empty() {
            r.right()
        } else {
            self.places[0].x - s.s2
        };
        let tall = font::line_height(a.copy) + font::line_height(a.meta);
        let y = r.center().y - tall * 0.5;
        let row = Rect::new(x, y, (end - x).max(0.), font::line_height(a.copy));
        line_label(c, row, name, a.copy, bold, ink, false);
        let row = Rect::new(x, row.bottom(), row.width, font::line_height(a.meta));
        let ink = p.muted.with_opacity(shown);
        line_label(c, row, about, a.meta, FontWeight::Regular, ink, false);
        for (i, (icon, _)) in self.actions.iter().enumerate() {
            paint_round(c, &self.strip, (KEYS[i], self.places[i], *icon), None, ctx);
        }
    }
}

/// A car or a van from above with its nose toward `ahead`, or a dot.
fn paint_vehicle(
    c: &mut Canvas<'_>,
    vehicle: ArrivalVehicle,
    (at, ahead): (Point, Point),
    scale: f32,
    color: Color,
    t: &Theme,
) {
    let p = &t.palette;
    let edge = t.focus_width * scale;
    if vehicle == ArrivalVehicle::Other {
        let r = t.spacing.s2 * scale;
        c.fill_circle(at, r + edge, p.surface);
        c.fill_circle(at, r, color);
        return;
    }
    let angle = ahead.x.atan2(-ahead.y);
    // Half the length and half the width.
    let (long, wide) = match vehicle {
        ArrivalVehicle::Van => (15.5, 7.6),
        _ => (14., 6.8),
    };
    let shape = |points: &[(f32, f32)], radius: f32, more: f32| {
        let grown = |v: f32| {
            if v == 0. {
                0.
            } else {
                v * scale + more * v.signum()
            }
        };
        let points: Vec<_> = points
            .iter()
            .map(|(x, y)| add(at, rotated(Point::new(grown(*x), grown(*y)), angle)))
            .collect();
        soft_shape(&points, radius * scale + more)
    };
    let body = [(-wide, -long), (wide, -long), (wide, long), (-wide, long)];
    c.fill_polygon(&shape(&body, 4.6, edge), p.surface);
    c.fill_polygon(&shape(&body, 4.6, 0.), color);
    let glass = on_color(color, t);
    let front = -long * 0.5;
    let narrow = wide - 1.7;
    let pane = [
        (-narrow, front - 1.4),
        (narrow, front - 1.4),
        (narrow - 0.9, front + 3.),
        (-narrow + 0.9, front + 3.),
    ];
    c.fill_polygon(&shape(&pane, 1.2, 0.), glass);
    if vehicle == ArrivalVehicle::Van {
        // The doors of the box.
        let line = [
            (-narrow, long - 3.4),
            (narrow, long - 3.4),
            (narrow, long - 2.4),
            (-narrow, long - 2.4),
        ];
        c.fill_polygon(&shape(&line, 0.3, 0.), glass.with_alpha(0.7));
    } else {
        let back = long * 0.62;
        let pane = [
            (-narrow + 0.9, back - 1.6),
            (narrow - 0.9, back - 1.6),
            (narrow, back + 1.2),
            (-narrow, back + 1.2),
        ];
        c.fill_polygon(&shape(&pane, 1., 0.), glass);
    }
}

impl Widget for ArrivalCard {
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
        let area = bounds.inset(Insets::all(GlanceCard::margin(t)));
        let line = font::line_height;
        self.strip.start();
        self.places = [Rect::ZERO; 2];
        let (picture, title, detail, mut stages);
        let mut person = Rect::ZERO;
        match size {
            GlanceSize::Small => {
                let y = words.bottom() - line(a.meta);
                detail = Rect::new(words.x, y, words.width, line(a.meta));
                let y = y - line(a.heading);
                title = Rect::new(words.x, y, words.width, line(a.heading));
                picture = Rect::new(area.x, area.y, area.width, title.y - area.y + s.s1);
                stages = Rect::ZERO;
            }
            GlanceSize::Medium => {
                let width = (words.width * 0.42).round();
                title = Rect::new(words.x, words.y, width, line(a.display));
                detail = Rect::new(words.x, title.bottom(), width, line(a.copy));
                let tall = line(a.meta) + s.s1_5 + s.s1;
                stages = Rect::new(words.x, words.bottom() - tall, width, tall);
                let x = words.x + width * 0.8;
                picture = Rect::new(x, area.y, area.right() - x, area.height);
            }
            GlanceSize::Large => {
                let mut y = words.bottom();
                if self.person.is_some() {
                    let tall = t.control_heights.lg.max(ctx.control_height());
                    y -= tall;
                    person = Rect::new(words.x, y, words.width, tall);
                    y -= s.s4;
                    let gap = if ctx.compact { s.touch_gap } else { s.s2 };
                    let count = self.actions.len();
                    for (i, (_, name)) in self.actions.iter().enumerate() {
                        let x = words.right() - (tall + gap) * (count - i) as f32 + gap;
                        self.places[i] = Rect::new(x, y + s.s4, tall, tall);
                        self.strip.add(KEYS[i], name, self.places[i], None, false);
                    }
                }
                let tall = s.s1 + s.s1_5 + line(a.meta);
                stages = Rect::new(words.x, y - tall, words.width, tall);
                if !self.stages.is_empty() {
                    y -= tall + s.s3;
                }
                y -= line(a.copy);
                detail = Rect::new(words.x, y, words.width, line(a.copy));
                y -= line(a.display);
                title = Rect::new(words.x, y, words.width, line(a.display));
                picture = Rect::new(area.x, area.y, area.width, y - area.y);
            }
        }
        if self.stages.is_empty() {
            stages = Rect::ZERO;
        }
        for (key, place) in [
            (PICTURE, picture),
            (TITLE, title),
            (DETAIL, detail),
            (STAGES, stages),
            (PERSON, person),
        ] {
            self.card.part(key, place, ctx);
        }
        let state = self.card.state();
        let stage = self.stages.get(self.stage).map_or("", String::as_str);
        let mut said = Vec::new();
        if state.has_value() {
            said.extend([self.headline.0.as_str(), &self.headline.1]);
        }
        if let Some((name, about)) = &self.person {
            said.extend([name.as_str(), about]);
        }
        said.extend(state.words());
        let mut children = self.strip.nodes();
        let stage = spoken([stage]);
        if !stage.is_empty() && state.has_value() {
            children.push(
                LayoutNode::new(self.live, &stage, WidgetRole::Text, title).with_semantics(
                    Semantics::new(AccessRole::StaticText)
                        .named(&stage)
                        .live(LivePoliteness::Polite),
                ),
            );
        }
        LayoutNode::new(self.id(), &self.title, WidgetRole::Surface, bounds)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(spoken([self.title.as_str()]))
                    .described(spoken(said)),
            )
            .with_contrast(t.palette.muted, t.palette.surface, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, a) = (&t.palette, t.type_scale);
        let state = self.card.state();
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        let fade = match self.card.size() {
            GlanceSize::Small => GlanceFade::new(GlanceEdge::Bottom, 0., picture.height * 0.3),
            GlanceSize::Medium => GlanceFade::new(GlanceEdge::Left, 0., picture.width * 0.32),
            GlanceSize::Large => GlanceFade::new(GlanceEdge::Bottom, 0., picture.height * 0.26),
        };
        self.card
            .paint_picture(c, picture, Some(fade), t, |c, r| self.paint_way(c, r, t));
        let small = self.card.size() == GlanceSize::Small;
        let title = self.card.drawn(TITLE);
        let bold = FontWeight::SemiBold;
        let time = if state.has_value() {
            self.headline.0.as_str()
        } else {
            "\u{2013}"
        };
        let largest = if small { a.heading } else { a.display };
        let tall = fitted(time, [largest, a.heading, a.copy_lg], bold, title.width);
        line_label(c, title, time, tall, bold, state.ink(t), false);
        let low = if small { a.meta } else { a.copy };
        let detail = self.card.drawn(DETAIL);
        self.card
            .paint_detail(c, detail, &self.headline.1, low, p.muted, t);
        self.paint_stages(c, self.card.drawn(STAGES), t);
        self.paint_person(c, self.card.drawn(PERSON), ctx);
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.going.is_moving()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = e {
            if !self.wants_tick() {
                return EventResponse::IGNORED;
            }
            self.card.advance(*dt_ms, &ctx.theme.motion);
            self.going.advance(*dt_ms, &ctx.theme.motion);
            return EventResponse {
                needs_repaint: true,
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        let result = self.strip.handle_event(e, ctx);
        if let Some(key) = self.strip.take_action() {
            self.press(&key);
        }
        result
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let key = self.strip.key_of(id);
        if let Some(key) = key.filter(|_| *action == AccessAction::Press) {
            self.press(&key);
            return EventResponse::HANDLED_REPAINT;
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
}
