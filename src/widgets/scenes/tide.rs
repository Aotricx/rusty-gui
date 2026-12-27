use super::*;

/// A tide chart built from consecutive highs and lows supplied by the app.
pub type TideChart = ScenePanel<TideLeg>;

/// Two consecutive water levels, relative to the same local datum.
#[derive(Clone, Debug)]
pub struct TideLeg {
    station: String,
    start: u16,
    end: u16,
    from: i32,
    to: i32,
}
impl TideLeg {
    /// Times are minutes after local midnight. Heights are in centimetres.
    pub fn new(station: impl Into<String>, start: u16, from: i32, end: u16, to: i32) -> Self {
        Self {
            station: station.into(),
            start: start % 1440,
            end: end % 1440,
            from,
            to,
        }
    }
    /// Clock minutes between turns, allowing the second to be after midnight.
    pub fn duration_minutes(&self) -> u16 {
        (self.end + 1440 - self.start) % 1440
    }
    fn level(cm: i32) -> String {
        format!("{:.2} m", f64::from(cm) / 100.).replace('-', "−")
    }
}
impl ScenePage for TideLeg {
    const NAME: &'static str = "tide";
    fn heading(&self) -> String {
        let trend = match self.from.cmp(&self.to) {
            std::cmp::Ordering::Less => "Rising",
            std::cmp::Ordering::Greater => "Falling",
            _ => "Level",
        };
        format!("{trend}   ·   {}", self.station)
    }
    fn detail(&self) -> String {
        let mins = self.duration_minutes();
        format!(
            "{}h {:02}m   ·   {} → {}",
            mins / 60,
            mins % 60,
            Self::level(self.from),
            Self::level(self.to)
        )
    }
    fn description(&self) -> String {
        format!(
            "{}, {} at {}, {} at {}",
            self.heading(),
            Self::level(self.from),
            time(self.start),
            Self::level(self.to),
            time(self.end)
        )
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (s, p, a) = (t.spacing, &t.palette, t.type_scale);
        let water = data_color(t, 2);
        let scale = if self.to > self.from {
            1.
        } else if self.to < self.from {
            -1.
        } else {
            0.
        };
        let curve = |x: f32| {
            at(
                r,
                x,
                0.37 + scale * 0.21 * ((x - 0.14) / 0.72 * std::f32::consts::PI).cos(),
            )
        };
        let mut points: Vec<_> = (0..=100).map(|i| curve(i as f32 / 100.)).collect();
        points.push(at(r, 1., 1.));
        points.push(at(r, 0., 1.));
        c.fill_polygon(&points, p.surface.mix(water, 0.18));
        for i in 0..4 {
            let mut wave = vec![];
            for j in 0..=100 {
                let x = j as f32 / 100.;
                let mut point = curve(x);
                point.y += (r.bottom() - point.y)
                    * (0.19 + 0.13 * i as f32 + 0.05 * (x * 12. + i as f32).sin());
                wave.push(point);
            }
            wave.extend([at(r, 1., 1.), at(r, 0., 1.)]);
            c.fill_polygon(
                &wave,
                p.surface.mix(
                    water.mix(data_color(t, 0), i as f32 / 4.),
                    0.26 + 0.08 * i as f32,
                ),
            );
        }
        for pair in points[..101].windows(2) {
            c.draw_line(pair[0], pair[1], t.focus_width, water);
        }
        for (x, when) in [(0.14, self.start), (0.86, self.end)] {
            let pos = curve(x);
            let w = (a.copy * 7.).min(r.width * 0.44);
            // The pill grows with large text.
            let h = s.s6.max(a.copy + s.s2);
            let label = Rect::new(
                (pos.x - w * 0.5).clamp(r.x + s.s1, (r.right() - w - s.s1).max(r.x + s.s1)),
                r.bottom() - h - s.s2,
                w,
                h,
            );
            c.draw_line(pos, Point::new(pos.x, label.y), t.border_width(), p.text);
            c.fill_circle(pos, s.s1_5, water);
            c.fill_circle(pos, s.s1, p.surface);
            c.fill_rounded_rect(label, CornerRadii::all(t.radii.pill), p.surface);
            line_label(
                c,
                label,
                &time(when),
                a.copy,
                FontWeight::Medium,
                p.text,
                true,
            );
        }
    }
}
