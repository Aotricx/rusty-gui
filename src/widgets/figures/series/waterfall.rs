use super::*;
struct Step {
    before: f64,
    delta: f64,
    after: f64,
    scale: Scale,
}
impl SeriesChart {
    /// Shows how each signed change moves a running balance from its opening value.
    /// After a missing change or overflow the balance is unknown.
    pub fn waterfall<N: Into<String>>(
        title: impl Into<String>,
        opening: f64,
        changes: impl IntoIterator<Item = (N, f64)>,
    ) -> Self {
        let mut balance = opening;
        let data: Vec<_> = changes
            .into_iter()
            .map(|(name, delta)| {
                let before = balance;
                balance += delta;
                (name, before, delta, balance)
            })
            .collect();
        let scale = Scale::new(std::iter::once(opening).chain(data.iter().map(|v| v.3)));
        let rows = data
            .into_iter()
            .map(|(name, before, delta, after)| {
                Row::new(
                    name,
                    after.is_finite().then_some(Step {
                        before,
                        delta,
                        after,
                        scale,
                    }),
                )
            })
            .collect();
        let mut chart = Self::new(title, "Change   ·   Balance after each step", rows);
        chart.note_width = true;
        chart
    }
}
impl Mark for Step {
    fn summary(&self, f: &Numbers) -> String {
        f.signed(self.delta)
    }
    fn note(&self, f: &Numbers) -> String {
        f.value(self.after)
    }
    fn cells(&self, f: &Numbers) -> Vec<String> {
        vec![
            format!("Before {}", f.value(self.before)),
            format!("Change {}", self.summary(f)),
            format!("Balance {}", self.note(f)),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, p: Plot<'_>) {
        let a = self.scale.at(self.before);
        let b = self.scale.at(self.after);
        let s = p.t.spacing;
        let h = s.s3.min(p.r.height);
        let y = p.r.center().y;
        p.bar(c, 0., 1., p.t.border_width(), p.t.palette.border_subtle);
        let ink = if b < a { data_color(p.t, 1) } else { p.ink };
        let x = p.x(b);
        let start = p.x(a);
        let head = (x - start).abs().min(s.s2) * (x - start).signum();
        if a == b {
            p.tick(c, b, p.t.palette.muted);
            return;
        }
        let point = |x, dy| Point::new(x, y + dy);
        c.fill_polygon(
            &[
                point(start, -h / 2.),
                point(x - head, -h / 2.),
                point(x, 0.),
                point(x - head, h / 2.),
                point(start, h / 2.),
            ],
            ink,
        );
    }
}
