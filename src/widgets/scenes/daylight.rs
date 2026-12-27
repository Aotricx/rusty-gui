use super::*;

/// Compares daylight windows and marks a chosen time along the sun's arc.
pub type DaylightPanel = ScenePanel<SunDay>;

/// Local sunrise, sunset and observation time, in minutes after midnight.
#[derive(Clone, Debug)]
pub struct SunDay {
    label: String,
    rise: u16,
    set: u16,
    now: Option<u16>,
}
impl SunDay {
    /// The sunset can fall after midnight. Equal endpoints mean no daylight.
    /// Supply the current minute for today and `None` for other dates.
    pub fn new(label: impl Into<String>, rise: u16, set: u16, now: impl Into<Option<u16>>) -> Self {
        Self {
            label: label.into(),
            rise: rise % 1440,
            set: set % 1440,
            now: now.into().map(|m| m % 1440),
        }
    }
    /// Minutes from sunrise to sunset, across midnight if needed.
    pub fn duration_minutes(&self) -> u16 {
        (self.set + 1440 - self.rise) % 1440
    }
    /// Whether the observation falls in the half-open daylight interval.
    pub fn is_daylight(&self) -> bool {
        self.now.is_some() && self.elapsed() < self.duration_minutes()
    }
    fn elapsed(&self) -> u16 {
        (self.now.unwrap_or_default() + 1440 - self.rise) % 1440
    }
}
impl ScenePage for SunDay {
    const NAME: &'static str = "day";
    fn heading(&self) -> String {
        let duration = self.duration_minutes();
        format!("{}h {:02}m daylight", duration / 60, duration % 60)
    }
    fn detail(&self) -> String {
        self.now.map_or_else(
            || self.label.clone(),
            |m| format!("{}   ·   Now {}", self.label, time(m)),
        )
    }
    fn description(&self) -> String {
        format!(
            "{}, {}, sunrise {}, sunset {}",
            self.heading(),
            self.detail(),
            time(self.rise),
            time(self.set)
        )
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (s, a, p) = (t.spacing, t.type_scale, &t.palette);

        let orange = data_color(t, 1);
        let horizon = at(r, 0., 0.68).y;
        let label_width = [self.rise, self.set]
            .map(|when| {
                crate::font::measure_text(&time(when), a.copy_lg, FontWeight::SemiBold).width
            })
            .into_iter()
            .fold(s.s8 * 2., f32::max)
            .min(r.width * 0.5);
        let inset = (label_width * 0.5 + s.s1)
            .max(r.width * 0.1)
            .min(r.width * 0.25);
        let path = |fraction: f32| {
            at(
                r,
                (inset + fraction * (r.width - 2. * inset)) / r.width,
                0.68 - 0.5 * (fraction * std::f32::consts::PI).sin(),
            )
        };
        let progress = f32::from(self.elapsed()) / f32::from(self.duration_minutes().max(1));
        let mut points = Vec::new();
        for i in 0..=96 {
            points.push(path(i as f32 / 96.));
        }
        c.fill_polygon(&points, p.surface.mix(orange, 0.09));
        for (i, pair) in points.windows(2).enumerate() {
            if i as f32 / 96. < progress.min(1.) && self.is_daylight() {
                c.draw_line(pair[0], pair[1], s.s1, orange);
            } else if i % 3 == 0 {
                c.draw_line(pair[0], pair[1], t.focus_width, p.muted);
            }
        }
        c.draw_line(
            Point::new(r.x, horizon),
            Point::new(r.right(), horizon),
            t.border_width(),
            p.muted,
        );
        for (x, label, when) in [(0., "Sunrise", self.rise), (1., "Sunset", self.set)] {
            let rect = Rect::new(
                path(x).x - label_width * 0.5,
                horizon + s.s1,
                label_width,
                a.label + s.s1,
            );
            line_label(c, rect, label, a.label, FontWeight::Medium, p.muted, true);
            line_label(
                c,
                Rect::new(rect.x, rect.bottom(), rect.width, a.copy_lg + s.s1),
                &time(when),
                a.copy_lg,
                FontWeight::SemiBold,
                p.text,
                true,
            );
        }
        if self.is_daylight() {
            let here = path(progress);
            c.draw_line(here, Point::new(here.x, horizon), t.border_width(), p.muted);
            for radius in [s.s6, s.s4] {
                c.fill_circle(here, radius, orange.with_alpha(0.16));
            }
            c.fill_circle(here, s.s3, orange);
            c.fill_circle(here, s.s2, orange.mix(p.surface, 0.32));
        }
    }
}
