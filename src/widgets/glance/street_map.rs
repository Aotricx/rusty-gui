//! A quiet street map from lines that the app supplies.
use super::line::*;
use crate::{
    font,
    graphics::{CanvasText, Frame, Geometry},
    prelude::*,
    theme_presets,
};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

/// A street of a [`StreetMap`]. Places are meters east and south of any fixed point.
#[derive(Clone, Debug)]
pub struct MapStreet {
    name: String,
    line: Line,
    width: f32,
    /// Distances at which other streets meet it, for the places of its name.
    meets: Vec<f32>,
}
impl MapStreet {
    /// A street along `points`, twelve meters wide. An empty name is not written.
    pub fn new(name: impl Into<String>, points: impl IntoIterator<Item = Point>) -> Self {
        Self {
            name: name.into(),
            line: Line::new(points),
            width: 12.,
            meets: Vec::new(),
        }
    }
    /// Sets the width in meters.
    #[must_use]
    pub fn with_width(mut self, meters: f32) -> Self {
        self.width = meters.max(1.);
        self
    }
}

/// What covers a piece of land.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum MapGround {
    /// A house or a hall.
    Building,
    /// Grass and trees.
    Park,
    /// A river, a lake or the sea.
    Water,
}

/// Where two streets meet: the place, both directions, both widths, and which arms go on.
#[derive(Clone, Debug)]
struct Crossing {
    at: Point,
    along: [Point; 2],
    width: [f32; 2],
    arms: [[bool; 2]; 2],
}

/// Streets, buildings, parks and water around a route. The app supplies all of it; nothing is
/// loaded from anywhere.
#[derive(Clone, Debug, Default)]
pub struct StreetMap {
    streets: Vec<MapStreet>,
    ground: Vec<(MapGround, Vec<Point>)>,
    crossings: Vec<Crossing>,
}
impl StreetMap {
    /// A map of these streets.
    pub fn new(streets: impl IntoIterator<Item = MapStreet>) -> Self {
        let mut map = Self {
            streets: streets.into_iter().filter(|s| !s.line.is_empty()).collect(),
            ..Self::default()
        };
        map.find_crossings();
        map
    }
    /// Adds the outline of a building, a park or water.
    #[must_use]
    pub fn with_ground(
        mut self,
        kind: MapGround,
        outline: impl IntoIterator<Item = Point>,
    ) -> Self {
        let outline: Vec<_> = outline
            .into_iter()
            .filter(|p| p.x.is_finite() && p.y.is_finite())
            .collect();
        if outline.len() > 2 {
            self.ground.push((kind, outline));
        }
        self
    }
    fn find_crossings(&mut self) {
        let mut meets = vec![Vec::new(); self.streets.len()];
        for i in 0..self.streets.len() {
            for j in i + 1..self.streets.len() {
                let (one, two) = (&self.streets[i], &self.streets[j]);
                for (a, from) in one.line.points.windows(2).zip(&one.line.at) {
                    for (b, start) in two.line.points.windows(2).zip(&two.line.at) {
                        let (u, v) = (sub(a[1], a[0]), sub(b[1], b[0]));
                        let cross = u.x * v.y - u.y * v.x;
                        if cross.abs() < 1e-3 * length(u) * length(v) {
                            continue;
                        }
                        let gap = sub(b[0], a[0]);
                        let s = (gap.x * v.y - gap.y * v.x) / cross;
                        let t = (gap.x * u.y - gap.y * u.x) / cross;
                        // A street that ends at the middle of another one still meets it.
                        let slack = |d: Point| 1. / length(d).max(1.);
                        let inside = |t: f32, e: f32| t >= -e && t <= 1. + e;
                        if !inside(s, slack(u)) || !inside(t, slack(v)) {
                            continue;
                        }
                        let far = [from + s * length(u), start + t * length(v)];
                        let arms = |far: f32, line: &Line, other: f32| {
                            [far > other, line.length() - far > other]
                        };
                        self.crossings.push(Crossing {
                            at: add(a[0], times(u, s)),
                            along: [unit(u), unit(v)],
                            width: [one.width, two.width],
                            arms: [
                                arms(far[0], &one.line, two.width),
                                arms(far[1], &two.line, one.width),
                            ],
                        });
                        meets[i].push(far[0]);
                        meets[j].push(far[1]);
                    }
                }
            }
        }
        for (street, mut far) in self.streets.iter_mut().zip(meets) {
            far.push(0.);
            far.push(street.line.length());
            far.sort_by(f32::total_cmp);
            street.meets = far;
        }
    }
}

/// How the map lies under its window.
#[derive(Clone, Copy, Debug)]
pub(in crate::widgets) struct MapEye {
    /// The place on the map that is shown at `anchor`.
    pub center: Point,
    pub anchor: Point,
    /// Pixels for a meter.
    pub scale: f32,
    /// How far the map is turned, clockwise.
    pub turn: f32,
    pub window: Rect,
}
impl MapEye {
    pub fn show(&self, p: Point) -> Point {
        add(
            self.anchor,
            times(rotated(sub(p, self.center), self.turn), self.scale),
        )
    }
    pub fn line(&self, line: &Line) -> Line {
        Line {
            points: line.points.iter().map(|&p| self.show(p)).collect(),
            at: line.at.clone(),
        }
    }
    fn sees(&self, points: &[Point]) -> bool {
        let r = self.window;
        let all = |test: fn(&Point, Rect) -> bool| points.iter().all(|p| test(p, r));
        !(all(|p, r| p.x < r.x)
            || all(|p, r| p.x > r.right())
            || all(|p, r| p.y < r.y)
            || all(|p, r| p.y > r.bottom()))
    }
}

/// A name, its angle, its color and the scale of the screen.
type NameKey = (String, i32, u32, u32);

/// The names of streets as pictures, because they stand along their street.
#[derive(Debug, Default)]
pub(in crate::widgets) struct Names(RefCell<HashMap<NameKey, Arc<Geometry>>>);
impl Names {
    fn paint(
        &self,
        c: &mut Canvas<'_>,
        name: &str,
        (at, angle): (Point, f32),
        size: f32,
        ink: Color,
    ) {
        // Where the host writes the text, as a browser does, there are no letters to turn.
        if !font::has_system_truetype() {
            if angle.abs() < 0.05 {
                let wide = font::measure_text(name, size, FontWeight::Regular);
                let corner = Point::new(at.x - wide.width * 0.5, at.y - wide.height * 0.5);
                c.draw_text(name, corner, size, FontWeight::Regular, ink);
            }
            return;
        }
        let scale = c.scale_factor();
        let key = (
            name.to_owned(),
            (angle * 200.).round() as i32,
            u32::from_be_bytes([ink.r, ink.g, ink.b, ink.a]),
            (scale * 100.) as u32,
        );
        let wide = font::measure_text(name, size, FontWeight::Regular);
        let side = (wide.width + wide.height + 2.).ceil();
        let mut kept = self.0.borrow_mut();
        // A map that turns needs new pictures all the time.
        if kept.len() > 96 {
            kept.clear();
        }
        let picture = kept.entry(key).or_insert_with(|| {
            let mut frame = Frame::new(Size::new(side, side), scale);
            frame.translate(Point::new(side * 0.5, side * 0.5));
            frame.rotate(angle);
            frame.text(CanvasText::new(
                name,
                Point::new(-wide.width * 0.5, -wide.height * 0.5),
                size,
                FontWeight::Regular,
                ink,
            ));
            Arc::new(frame.into_geometry())
        });
        picture.paint(c, Point::new(at.x - side * 0.5, at.y - side * 0.5));
    }
}

/// Streets are the paper of the card in light. In dark they are a little lighter than the card,
/// or the map would be hard to make out.
pub(in crate::widgets) fn road_color(t: &Theme) -> Color {
    match t.mode {
        ThemeMode::Light => t.palette.surface,
        ThemeMode::Dark => t.palette.surface.mix(t.palette.text, 0.13),
    }
}

/// Paints the land, the streets with round corners between them, and their names. Names stand
/// inside `inner` and keep away from `route` and from the arrow, all in pixels. They come and go
/// softly, because the map moves.
pub(in crate::widgets) fn paint_map(
    c: &mut Canvas<'_>,
    map: &StreetMap,
    view: &MapEye,
    (names, inner, (arrow, halo)): (&Names, Rect, (Point, f32)),
    route: &[Point],
    state: &super::GlanceState,
    t: &Theme,
) {
    let p = &t.palette;
    let land = p.surface_sunken;
    let road = road_color(t);
    c.fill_rect(view.window, land);
    let shade = |kind: MapGround| match kind {
        MapGround::Building => land.mix(
            p.border_subtle,
            if t.mode == ThemeMode::Dark { 0.55 } else { 0.4 },
        ),
        MapGround::Park => land.mix(state.tint(theme_presets::data_color(t, 5), t), 0.14),
        MapGround::Water => land.mix(state.tint(theme_presets::data_color(t, 0), t), 0.2),
    };
    for (kind, outline) in &map.ground {
        let outline: Vec<_> = outline.iter().map(|&q| view.show(q)).collect();
        if view.sees(&outline) {
            let soft = match kind {
                MapGround::Building => t.radii.xs,
                _ => t.radii.lg,
            };
            c.fill_polygon(&soft_shape(&outline, soft), shade(*kind));
        }
    }
    let near = view.window.inflate(40.);
    for street in &map.streets {
        let points: Vec<_> = street.line.points.iter().map(|&q| view.show(q)).collect();
        stroke(c, &points, (street.width * view.scale, false), road, near);
    }
    // The corner of a block is round: a street gets a little of it at every crossing.
    for x in &map.crossings {
        let at = view.show(x.at);
        if !near.contains(at) {
            continue;
        }
        let [u, v] = x.along.map(|d| rotated(d, view.turn));
        let half = x.width.map(|w| w * view.scale * 0.5);
        for (i, a) in [-1., 1.].into_iter().enumerate() {
            for (j, b) in [-1., 1.].into_iter().enumerate() {
                if !(x.arms[0][i] && x.arms[1][j]) {
                    continue;
                }
                let (u, v) = (times(u, a), times(v, b));
                let sine = (u.x * v.y - u.y * v.x).abs().max(0.2);
                let corner = add(at, add(times(u, half[1] / sine), times(v, half[0] / sine)));
                let cut = t.radii.md;
                let mut wedge = vec![corner];
                let (from, to) = (add(corner, times(u, cut)), add(corner, times(v, cut)));
                for k in 0..=8 {
                    let k = k as f32 / 8.;
                    let q = add(
                        times(from, (1. - k) * (1. - k)),
                        times(corner, 2. * k * (1. - k)),
                    );
                    wedge.push(add(q, times(to, k * k)));
                }
                c.fill_polygon(&wedge, road);
            }
        }
    }
    let size = t.type_scale.meta;
    let ink = p
        .muted
        .mix(road, if t.mode == ThemeMode::Dark { 0.1 } else { 0.25 });
    for street in &map.streets {
        if street.name.is_empty() || street.width * view.scale < size {
            continue;
        }
        let name = crate::untrusted::display_text(&street.name);
        let wide = font::measure_text(&name, size, FontWeight::Regular).width;
        for part in street.meets.windows(2) {
            let room = (part[1] - part[0]) * view.scale - street.width * view.scale;
            if room < wide {
                continue;
            }
            let (at, way) = street.line.place((part[0] + part[1]) * 0.5);
            let (at, way) = (view.show(at), rotated(way, view.turn));
            let along = (arrow.x - at.x) * way.x + (arrow.y - at.y) * way.y;
            let near = add(at, times(way, along.clamp(-wide * 0.5, wide * 0.5)));
            let mut free = length(sub(arrow, near)) - halo;
            // A name that does not fit in the window is not begun.
            let ends = [-0.5, 0.5].map(|k| add(at, times(way, wide * k)));
            for e in ends {
                let side = (e.x - inner.x).min(inner.right() - e.x);
                free = free
                    .min(side)
                    .min((e.y - inner.y).min(inner.bottom() - e.y));
            }
            // Eight steps, so that the pictures of the names can be used again.
            let seen = (free / size * 8.).floor().clamp(-1., 8.) / 8.;
            if seen <= 0. {
                continue;
            }
            let crossed = route.windows(2).any(|s| {
                // The middle of the name and both of its ends keep clear of the route.
                [-0.5, 0., 0.5].iter().any(|k| {
                    let q = add(at, times(way, wide * k));
                    let d = sub(s[1], s[0]);
                    let along = sub(q, s[0]);
                    let k = (along.x * d.x + along.y * d.y) / (d.x * d.x + d.y * d.y).max(1e-6);
                    length(sub(q, add(s[0], times(d, k.clamp(0., 1.))))) < size
                })
            });
            if crossed {
                continue;
            }
            // Read from below or from the right, never upside down.
            let mut angle = way.y.atan2(way.x);
            if angle > std::f32::consts::FRAC_PI_2 + 0.01 {
                angle -= std::f32::consts::PI;
            } else if angle <= -std::f32::consts::FRAC_PI_2 + 0.01 {
                angle += std::f32::consts::PI;
            }
            names.paint(c, &name, (at, angle), size, ink.with_opacity(seen));
        }
    }
}
