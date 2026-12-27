use super::*;
use crate::AccessActionKind;

/// Temperature scale for the whole forecast.
#[derive(Clone, Copy, Debug)]
pub enum TemperatureUnit {
    /// Degrees Celsius.
    Celsius,
    /// Degrees Fahrenheit.
    Fahrenheit,
}
impl TemperatureUnit {
    fn format(self, value: f64) -> String {
        match self {
            Self::Celsius => format!("{}°C", value.round() as i32),
            Self::Fahrenheit => format!("{}°F", (value * 1.8 + 32.).round() as i32),
        }
    }
}
/// The visible conditions at a forecast hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Sky {
    /// Sun or moon between clouds.
    PartlyCloudy,
    /// Reduced visibility.
    Fog,
    /// Lightning and rain.
    Thunderstorm,
    /// Unobscured sun or moon.
    Clear,
    /// Cloud cover.
    Cloudy,
    /// Showers.
    Rain,
    /// Snowfall.
    Snow,
}

/// One local reading. The app supplies the place and Celsius temperature.
#[derive(Clone, Debug)]
pub struct Forecast {
    place: String,
    hour: u8,
    celsius: f64,
    rise: u16,
    set: u16,
    unit: Option<TemperatureUnit>,
    feels: Option<f64>,
    chance: Option<u8>,
    range: Option<(f64, f64)>,
    sky: Sky,
}
/// What is known about an hour.
pub(in crate::widgets) struct Reading<'a> {
    pub place: &'a str,
    pub celsius: f64,
    pub feels: Option<f64>,
    pub chance: Option<u8>,
    pub range: Option<(f64, f64)>,
    pub sky: Sky,
}
/// The lit part of a young moon: its round limb, then back along the edge of the shadow.
fn crescent(center: Point, radius: f32) -> Vec<Point> {
    // The light comes from below, where the sun went down.
    let (sin, cos) = 2.55f32.sin_cos();
    let steps = 48;
    let arc = |depth: f32, i: usize| {
        let (along, out) = (i as f32 / steps as f32 * std::f32::consts::PI).sin_cos();
        let (x, y) = (along * depth * radius, out * radius);
        Point::new(center.x + x * cos - y * sin, center.y + x * sin + y * cos)
    };
    (0..=steps)
        .map(|i| arc(1., i))
        .chain((1..steps).rev().map(|i| arc(0.42, i)))
        .collect()
}

/// The outline of a cloud that is `width` wide and stands on `base`, its lower left corner.
fn cloud(base: Point, width: f32) -> Vec<Point> {
    // Middle and radius of each puff, in widths of the cloud.
    let puffs = [(0.12, 0.12), (0.34, 0.18), (0.60, 0.23), (0.86, 0.14)];
    let foot = 0.055;
    let steps = 72;
    let edge = |x: f32| {
        puffs
            .iter()
            .map(|(middle, radius): &(f32, f32)| {
                foot + (radius * radius - (x - middle) * (x - middle))
                    .max(0.)
                    .sqrt()
            })
            .fold(0., f32::max)
    };
    // The lower corners are round.
    let lift = |x: f32| {
        let near = x.min(1. - x).min(foot);
        foot - (foot * foot - (foot - near) * (foot - near)).max(0.).sqrt()
    };
    let point = |x: f32, y: f32| Point::new(base.x + x * width, base.y - y * width);
    (0..=steps)
        .map(|i| i as f32 / steps as f32)
        .map(|x| point(x, edge(x).max(lift(x))))
        .chain(
            (0..=steps)
                .rev()
                .map(|i| i as f32 / steps as f32)
                .map(|x| point(x, lift(x))),
        )
        .collect()
}

impl Forecast {
    /// Hours outside the day wrap to the following day.
    pub fn new(place: impl Into<String>, hour: u8, celsius: impl Into<f64>, sky: Sky) -> Self {
        Self {
            place: place.into(),
            hour: hour % 24,
            celsius: celsius.into(),
            rise: 360,
            set: 1080,
            unit: None,
            feels: None,
            chance: None,
            range: None,
            sky,
        }
    }

    /// Sets local sunrise and sunset as minutes after midnight.
    #[must_use]
    pub fn with_daylight(mut self, rise: u16, set: u16) -> Self {
        self.rise = rise % 1440;
        self.set = set % 1440;
        self
    }
    /// Apparent temperature in Celsius.
    #[must_use]
    pub fn with_feels_like(mut self, degrees: f64) -> Self {
        self.feels = Some(degrees);
        self
    }
    /// Chance of precipitation in percent.
    #[must_use]
    pub fn with_rain_chance(mut self, percent: u8) -> Self {
        self.chance = Some(percent.min(100));
        self
    }
    /// Daily low and high in Celsius.
    #[must_use]
    pub fn with_range(mut self, low: f64, high: f64) -> Self {
        self.range = Some((low, high));
        self
    }
    /// Local hour, from zero through twenty-three.
    pub fn hour(&self) -> u8 {
        self.hour
    }
    fn scale(&self) -> TemperatureUnit {
        self.unit.unwrap_or_else(|| {
            if crate::locale::current().uses_fahrenheit() {
                TemperatureUnit::Fahrenheit
            } else {
                TemperatureUnit::Celsius
            }
        })
    }
    fn phase(&self) -> (bool, f32) {
        self.phase_at(f32::from(self.hour) * 60.)
    }
    /// Whether the sun is up at a minute of the day, and how much of the day or night is over.
    fn phase_at(&self, minute: f32) -> (bool, f32) {
        let elapsed = (minute - f32::from(self.rise)).rem_euclid(1440.);
        let length = f32::from((self.set + 1440 - self.rise) % 1440);
        if elapsed < length {
            (true, elapsed / length)
        } else {
            (false, (elapsed - length) / (1440. - length))
        }
    }
    /// Degrees of this hour, the lowest and the highest, without the letter of the unit.
    pub(in crate::widgets) fn degrees(&self, value: f64) -> String {
        let mut text = self.scale().format(value);
        text.pop();
        text
    }
    /// What the glance card shows of an hour.
    pub(in crate::widgets) fn reading(&self) -> Reading<'_> {
        Reading {
            place: &self.place,
            celsius: self.celsius,
            feels: self.feels,
            chance: self.chance,
            range: self.range,
            sky: self.sky,
        }
    }
    pub(in crate::widgets) fn set_unit(&mut self, unit: TemperatureUnit) {
        self.unit = Some(unit);
    }
    fn extras(&self, t: &Theme, width: f32) -> Vec<String> {
        let unit = self.scale();
        let mut result = vec![];
        let pair = |result: &mut Vec<String>, left: String, right: String, separator: &str| {
            let text = format!("{left}{separator}{right}");
            if crate::font::measure_text(&text, t.type_scale.copy, FontWeight::Regular).width
                <= width - 2. * t.spacing.s4
            {
                result.push(text);
            } else {
                result.extend([left, right]);
            }
        };
        let feels = self.feels.map(|v| format!("Feels like {}", unit.format(v)));
        let rain = self.chance.map(|n| format!("Rain {n}%"));
        match (feels, rain) {
            (Some(a), Some(b)) => pair(&mut result, a, b, "   ·   "),
            (Some(line), None) | (None, Some(line)) => result.push(line),
            (None, None) => {}
        }
        if let Some((lo, hi)) = self.range {
            pair(
                &mut result,
                format!("Low {}", unit.format(lo)),
                format!("High {}", unit.format(hi)),
                "  ",
            );
        }
        result
    }
}
impl ScenePage for Forecast {
    const NAME: &'static str = "forecast";
    fn heading(&self) -> String {
        format!("{}   {}", self.scale().format(self.celsius), self.place)
    }
    fn detail(&self) -> String {
        let sky = match self.sky {
            Sky::PartlyCloudy => "Partly cloudy".into(),
            other => format!("{other:?}"),
        };
        format!("{}   ·   {}", time(u16::from(self.hour) * 60), sky)
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        // Words stand on the front hill of the panel, so it has the color of a card in dark.
        let hill = match t.mode {
            ThemeMode::Dark => t.palette.surface,
            ThemeMode::Light => t.palette.text,
        };
        self.draw_at(f32::from(self.hour) * 60., hill, c, r, t);
    }
}
impl Forecast {
    /// Draws the sky of this hour with the sun or the moon where it is at a minute of the day.
    /// `hill` is the color of the hill in front.
    pub(in crate::widgets) fn draw_at(
        &self,
        minute: f32,
        hill: Color,
        c: &mut Canvas<'_>,
        r: Rect,
        t: &Theme,
    ) {
        let [blue, amber, sea, gold, violet] = [0, 1, 2, 3, 6].map(|i| data_color(t, i));
        let (sun, phase) = self.phase_at(minute);
        let light = (phase * std::f32::consts::PI).sin();
        let ink = if t.mode == ThemeMode::Dark {
            t.palette.surface
        } else {
            t.palette.text
        };
        let paper = if t.mode == ThemeMode::Dark {
            t.palette.text
        } else {
            t.palette.surface
        };
        let sky = if sun {
            violet.mix(blue, light)
        } else {
            ink.mix(blue, 0.32)
        };
        let horizon = if sun {
            amber.mix(gold, light).mix(paper, 0.32)
        } else {
            violet
        };
        let clouds = self.sky != Sky::Clear;
        let tint = |y: f32| {
            sky.mix(horizon, y)
                .mix(
                    t.palette.muted,
                    if self.sky == Sky::PartlyCloudy {
                        0.14
                    } else if clouds {
                        0.48
                    } else {
                        0.
                    },
                )
                .mix(paper, if sun { 0.31 } else { 0. })
        };
        // A continuous wash behind the ridges.
        let bands = 80;
        for i in 0..bands {
            let y = i as f32 / bands as f32;
            c.fill_rect(
                Rect::new(
                    r.x,
                    r.y + r.height * y,
                    r.width,
                    r.height / bands as f32 + t.border_width(),
                ),
                tint(y),
            );
        }
        let center = at(r, 0.12 + phase * 0.76, 0.67 - 0.43 * light);
        let radius = r.height.min(r.width) * 0.13;
        if !sun {
            for i in 0..43 {
                let star = at(
                    r,
                    (i * 53 % 97) as f32 / 97.,
                    (i * i * 7 % 83) as f32 / 148.,
                );
                // None shines through the dark part of the moon.
                if (star.x - center.x).hypot(star.y - center.y) < radius * 1.25 {
                    continue;
                }
                c.fill_circle(star, t.border_width() * (0.5 + (i % 3) as f32 * 0.3), paper);
            }
        }
        if !matches!(
            self.sky,
            Sky::Rain | Sky::Snow | Sky::Thunderstorm | Sky::Fog | Sky::Cloudy
        ) {
            // Many faint discs, closer together at the middle, so no ring shows an edge.
            let rings = 32;
            for i in (1..=rings).rev() {
                let spread = i as f32 / rings as f32;
                c.fill_circle(
                    center,
                    radius * (0.25 + 2.65 * spread),
                    paper.with_alpha(if sun { 0.014 } else { 0.009 }),
                );
            }
            if sun {
                c.fill_circle(center, radius, gold.mix(paper, 0.73));
            } else {
                c.fill_polygon(&crescent(center, radius), paper);
            }
        }
        if clouds {
            for (x, y, w) in [(0.10, 0.25, 0.30), (0.68, 0.40, 0.36), (0.42, 0.13, 0.17)] {
                c.fill_polygon(&cloud(at(r, x, y), r.width * w), tint(y).mix(paper, 0.55));
            }
        }
        for (i, color) in [
            violet.mix(ink, 0.25),
            blue.mix(ink, 0.48),
            sea.mix(ink, 0.72),
            hill,
        ]
        .into_iter()
        .enumerate()
        {
            // The ridges run past the sides, where a soft edge would let the sky through.
            let mut points = vec![at(r, -0.02, 1.02)];
            for j in -2..=98 {
                let x = j as f32 / 96.;
                let angle = x * 8. + i as f32 * 4.;
                let y = 0.54
                    + i as f32 * 0.12
                    + angle.sin() * 0.105
                    + (angle * 2.6).cos() * 0.035
                    + (angle * 10.).sin() * 0.008;
                points.push(at(r, x, y));
            }
            points.push(at(r, 1.02, 1.02));
            c.fill_polygon(&points, color);
        }
        if self.sky == Sky::Fog {
            for i in 0..6 {
                let y = 0.44 + i as f32 * 0.07;
                c.draw_line(
                    at(r, 0., y),
                    at(r, 1., y),
                    r.height * 0.105,
                    paper.with_alpha(0.22),
                );
            }
        }
        if self.sky == Sky::Thunderstorm {
            c.fill_polygon(
                &[
                    (0.58, 0.26),
                    (0.48, 0.45),
                    (0.53, 0.45),
                    (0.44, 0.68),
                    (0.62, 0.39),
                    (0.56, 0.39),
                    (0.65, 0.26),
                ]
                .map(|(x, y)| at(r, x, y)),
                paper,
            );
        }
        for i in 0..86 {
            let x = (i * 37 % 89) as f32 / 89.;
            let y = (i * i * 13 % 97) as f32 / 97.;
            let p = at(r, x, y);
            match self.sky {
                Sky::Rain | Sky::Thunderstorm => c.draw_line(
                    p,
                    at(r, x - 0.01, y + 0.055),
                    t.border_width(),
                    paper.with_alpha(0.62),
                ),
                Sky::Snow => {
                    c.fill_circle(p, t.border_width() * (1. + (i % 3) as f32 * 0.35), paper)
                }
                _ => break,
            }
        }
    }
}

/// An hourly forecast with a horizontal strip. Drag or wheel to browse, tap to
/// choose, or focus the strip and use arrows, Home and End.
pub struct WeatherPanel {
    id: WidgetId,
    hours: Vec<Forecast>,
    unit: Option<TemperatureUnit>,
    ids: Vec<WidgetId>,
    at: usize,
    changed: Option<usize>,
    first: usize,
    count: usize,
    step: f32,
    cells: Vec<Rect>,
    panel: ScenePanel<Forecast>,
    bounds: Rect,
    drag: Option<(usize, Point, usize, bool)>,
    hover: Option<usize>,
    wheel: crate::widgets::pick_list::RowWheel,
}
impl WeatherPanel {
    /// Hours in chronological order. The initial reading is the first.
    pub fn new(hours: impl IntoIterator<Item = Forecast>) -> Self {
        let mut panel = Self {
            id: WidgetId::next(),
            hours: vec![],
            unit: None,
            ids: vec![],
            at: 0,
            changed: None,
            first: 0,
            count: 0,
            step: 0.,
            cells: vec![],
            panel: ScenePanel::new([]),
            bounds: Rect::ZERO,
            drag: None,
            hover: None,
            wheel: Default::default(),
        };
        panel.set_pages(hours);
        panel
    }
    /// Overrides the region's default scale. Inputs are always Celsius.
    #[must_use]
    pub fn with_unit(mut self, unit: TemperatureUnit) -> Self {
        self.unit = Some(unit);
        for hour in &mut self.hours {
            hour.unit = self.unit;
        }
        self.select(self.at);
        self
    }
    /// Replaces the forecast, keeping the same index when possible.
    pub fn set_pages(&mut self, hours: impl IntoIterator<Item = Forecast>) {
        self.hours = hours
            .into_iter()
            .map(|mut h| {
                h.unit = self.unit;
                h
            })
            .collect();
        self.ids = (0..self.hours.len()).map(|_| WidgetId::next()).collect();
        self.drag = None;
        self.hover = None;
        self.cells.clear();
        self.select(self.at);
    }
    /// Current reading.
    pub fn current(&self) -> Option<&Forecast> {
        self.hours.get(self.at)
    }
    /// Returns and clears the most recent hour index chosen by the user.
    pub fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }
    /// Selects and reveals an hour by index.
    pub fn select(&mut self, index: usize) {
        self.at = index.min(self.hours.len().saturating_sub(1));
        self.changed = None;
        self.reveal();
        self.panel.set_pages(self.hours.get(self.at).cloned());
    }
    fn reveal(&mut self) {
        self.first = self
            .first
            .min(self.at)
            .max((self.at + 1).saturating_sub(self.count.max(1)))
            .min(self.hours.len().saturating_sub(self.count));
    }
    fn choose(&mut self, i: usize) {
        let old = self.at;
        self.select(i);
        if old != self.at {
            self.changed = Some(self.at);
        }
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.cells
            .iter()
            .position(|r| r.contains_half_open(p))
            .map(|i| self.first + i)
    }
    fn strip(&self, t: &Theme) -> f32 {
        if self.hours.len() < 2 {
            0.
        } else {
            t.type_scale.copy * 2. + t.spacing.s6 + t.spacing.s6
        }
    }
    // Reserve the same space for every hour so the strip stays under the finger.
    fn extra(&self, t: &Theme, width: f32) -> f32 {
        let count = self
            .hours
            .iter()
            .map(|h| h.extras(t, width).len())
            .max()
            .unwrap_or_default();
        count as f32 * (t.type_scale.copy + t.spacing.s1)
            + if self.hours.len() > 1 {
                t.spacing.s3
            } else {
                0.
            }
    }
    pub(in crate::widgets) fn sign(c: &mut Canvas<'_>, r: Rect, h: &Forecast, t: &Theme) {
        let s = t.spacing;
        let ink = t.palette.muted;
        let p = r.center();
        if matches!(h.sky, Sky::Clear | Sky::PartlyCloudy) {
            let side = s.s5;
            let icon = if h.phase().0 {
                IconName::Sun
            } else {
                IconName::Moon
            };
            crate::widgets::draw_icon(
                c,
                Rect::new(p.x - side * 0.5, p.y - side * 0.5, side, side),
                icon,
                t.input_border_width(),
                data_color(t, if h.phase().0 { 1 } else { 6 }),
            );
            if h.sky == Sky::Clear {
                return;
            }
        }
        if h.sky == Sky::Fog {
            for y in [-s.s1, 0., s.s1] {
                c.draw_line(
                    Point::new(p.x - s.s2, p.y + y),
                    Point::new(p.x + s.s2, p.y + y),
                    t.input_border_width(),
                    ink,
                );
            }
            return;
        }
        let y = if h.sky == Sky::PartlyCloudy {
            p.y + s.s1
        } else {
            p.y - s.s0_5
        };
        c.fill_circle(Point::new(p.x, y - s.s0_5), s.s1_5, ink);
        c.draw_line(
            Point::new(p.x - s.s1_5, y),
            Point::new(p.x + s.s1_5, y),
            s.s2,
            ink,
        );
        match h.sky {
            Sky::Rain | Sky::Snow => {
                for x in [-s.s1, 0., s.s1] {
                    let a = Point::new(p.x + x, y + s.s2);
                    if h.sky == Sky::Rain {
                        c.draw_line(
                            a,
                            Point::new(a.x - s.s0_5, a.y + s.s0_5),
                            t.input_border_width(),
                            ink,
                        );
                    } else {
                        c.fill_circle(a, t.input_border_width(), ink);
                    }
                }
            }
            Sky::Thunderstorm => c.draw_line(
                Point::new(p.x + s.s0_5, y + s.s1_5),
                Point::new(p.x - s.s0_5, y + s.s3),
                t.focus_width,
                ink,
            ),
            _ => {}
        }
    }
}
impl Widget for WeatherPanel {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let mut size = self.panel.measure(c, ctx);
        size.height += self.strip(ctx.theme) + self.extra(ctx.theme, size.width);
        c.constrain(size)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let s = t.spacing;
        self.bounds = r;
        let h = self.strip(t);
        let mut body = r;
        body.height -= h + self.extra(t, r.width);
        self.panel.layout(body, ctx);
        let name = self.current().map_or_else(
            || "No forecast available".into(),
            |v| {
                format!(
                    "{}, {} {}",
                    v.heading(),
                    v.detail(),
                    v.extras(t, r.width).join(", ")
                )
            },
        );
        let name = display_text(&name);
        let mut summary = Semantics::new(AccessRole::Group)
            .named(name.as_ref())
            .live(LivePoliteness::Polite);
        if self.hours.len() > 1 {
            summary =
                summary.with_actions(&[AccessActionKind::Increment, AccessActionKind::Decrement]);
        }
        let mut node = LayoutNode::new(self.id(), name.as_ref(), WidgetRole::Surface, r)
            .with_semantics(summary);
        self.cells.clear();
        if h == 0. {
            return node;
        }
        let area = r.inset(Insets::all(s.s4));
        let gap = s.touch_gap;
        let count = (((area.width + gap)
            / (t.control_heights.touch.max(t.type_scale.label * 4.) + gap))
            .floor() as usize)
            .max(1)
            .min(self.hours.len());
        if count != self.count {
            self.count = count;
            self.first = self.at.saturating_sub(count / 2);
            self.reveal();
        }
        self.step = (area.width + gap) / count as f32;
        let mut children = vec![];
        for i in self.first..self.first + count {
            let cell = Rect::new(
                area.x + (i - self.first) as f32 * self.step,
                area.bottom() - h,
                self.step - gap,
                h,
            );
            self.cells.push(cell);
            let v = &self.hours[i];
            let title = format!("{}  {}", v.detail(), v.scale().format(v.celsius));
            children.push(
                LayoutNode::new(self.ids[i], &title, WidgetRole::Control, cell)
                    .with_semantics(
                        Semantics::new(AccessRole::Tab)
                            .named(title)
                            .selected(i == self.at)
                            .with_place(i + 1, self.hours.len()),
                    )
                    .with_contrast(t.palette.text, t.palette.surface, false),
            );
        }
        node.children = children;
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let r = self.bounds;
        let radii = CornerRadii::all(t.radii.xxl);
        c.fill_rounded_rect(r, radii, p.surface);
        c.stroke_rounded_rect(r, radii, t.border_width(), p.border);
        self.panel.paint_content(c, ctx);
        let Some(v) = self.current() else {
            return;
        };
        let mut y = self.panel.footer(ctx).bottom();
        for line in v.extras(t, r.width) {
            let h = a.copy + s.s1;
            line_label(
                c,
                Rect::new(r.x + s.s4, y, r.width - 2. * s.s4, h),
                &line,
                a.copy,
                FontWeight::Regular,
                p.muted,
                false,
            );
            y += h;
        }
        for (j, &cell) in self.cells.iter().enumerate() {
            let i = j + self.first;
            let Some(hour) = self.hours.get(i) else {
                continue;
            };
            let selected = i == self.at;
            let corner = CornerRadii::all(t.radii.md);
            let fill = if self.drag.is_some_and(|(k, _, _, moved)| k == i && !moved) {
                p.press
            } else if self.hover == Some(i) {
                p.hover
            } else if selected {
                p.selected
            } else {
                p.surface
            };
            c.fill_rounded_rect(cell, corner, fill);
            if selected {
                c.fill_rounded_rect(
                    Rect::new(cell.center().x - s.s2, cell.bottom() - s.s1, s.s4, s.s0_5),
                    CornerRadii::all(t.radii.pill),
                    p.accent_ink,
                );
                if ctx.is_focus_visible(self.id) {
                    c.draw_focus_ring(cell, corner, t.focus_width, t.focus_offset, p.focus);
                }
            }
            let h = a.copy + s.s2;
            line_label(
                c,
                Rect::new(cell.x, cell.y, cell.width, h),
                &crate::locale::current().hour(hour.hour),
                a.label,
                FontWeight::Medium,
                p.text,
                true,
            );
            Self::sign(c, cell, hour, t);
            let degrees = hour.scale().format(hour.celsius);
            line_label(
                c,
                Rect::new(cell.x, cell.bottom() - h - s.s0_5, cell.width, h),
                &degrees[..degrees.len() - 1],
                a.copy,
                FontWeight::SemiBold,
                p.text,
                true,
            );
        }
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if id == self.id && self.hours.len() > 1 {
            let index = match action {
                AccessAction::Increment => self.at + 1,
                AccessAction::Decrement => self.at.saturating_sub(1),
                _ => return crate::widget::keyboard_action(self, id, action, ctx),
            };
            self.choose(index);
            return EventResponse::HANDLED_REPAINT;
        }
        if let Some(i) = self.ids.iter().position(|&x| x == id) {
            if matches!(action, AccessAction::Focus | AccessAction::Press) {
                self.choose(i);
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        crate::widget::keyboard_action(self, id, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.hours.len() < 2 {
            return EventResponse::IGNORED;
        }
        let max = self.hours.len().saturating_sub(self.count);
        match *e {
            Event::KeyDown { key: Key::Tab, .. } if ctx.focused.is_none() => {
                self.reveal();
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let i = match key {
                    Key::ArrowLeft => self.at.saturating_sub(1),
                    Key::ArrowRight => self.at + 1,
                    Key::Home => 0,
                    Key::End => self.hours.len() - 1,
                    _ => return EventResponse::IGNORED,
                };
                self.choose(i);
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            }
            | Event::Touch {
                phase: TouchPhase::Started,
                pos,
                ..
            } => {
                let Some(i) = self.hit(pos) else {
                    return EventResponse::IGNORED;
                };
                self.drag = Some((i, pos, self.first, false));
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerMove(pos)
            | Event::Touch {
                phase: TouchPhase::Moved,
                pos,
                ..
            } => {
                if let Some((_, start, first, moved)) = &mut self.drag {
                    let distance = start.x - pos.x;
                    *moved |= distance.abs().max((pos.y - start.y).abs()) > ctx.theme.spacing.s1;
                    if *moved {
                        self.first = first
                            .saturating_add_signed((distance / self.step).round() as isize)
                            .min(max);
                    }
                } else {
                    let hit = self.hit(pos);
                    let changed = hit != self.hover;
                    self.hover = hit;
                    return EventResponse {
                        needs_repaint: changed,
                        ..EventResponse::IGNORED
                    };
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            }
            | Event::Touch {
                phase: TouchPhase::Ended,
                pos,
                ..
            } => {
                let Some((i, _, _, moved)) = self.drag.take() else {
                    return EventResponse::IGNORED;
                };
                if !moved && self.hit(pos) == Some(i) {
                    self.choose(i);
                }
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self
                .cells
                .first()
                .is_some_and(|c| pos.y >= c.y && pos.y < c.bottom())
                && self.bounds.contains_half_open(pos) =>
            {
                let delta = if delta_x.abs() > delta_y.abs() {
                    delta_x
                } else if !ctx.compact {
                    delta_y
                } else {
                    return EventResponse::IGNORED;
                };
                if (delta > 0. && self.first == max) || (delta < 0. && self.first == 0) {
                    return EventResponse::IGNORED;
                }
                let Some(n) = self.wheel.steps(0., delta, ctx) else {
                    return EventResponse::IGNORED;
                };
                self.first = self.first.saturating_add_signed(n).min(max);
                self.hover = None;
            }
            Event::FocusLost
            | Event::Touch {
                phase: TouchPhase::Cancelled,
                ..
            } => {
                self.drag = None;
                self.hover = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
