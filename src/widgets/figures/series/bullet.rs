use super::*;

struct Bullet {
    actual: f64,
    target: f64,
    max: f64,
}
impl BarChart {
    /// Compares nonnegative actuals to individual targets on a shared scale.
    /// Supply (name, actual, target). Invalid pairs remain as missing rows.
    pub fn bullet<N: Into<String>>(
        title: impl Into<String>,
        data: impl IntoIterator<Item = (N, f64, f64)>,
    ) -> SeriesChart {
        let data: Vec<_> = data.into_iter().collect();
        let valid = |a: f64, b: f64| a.is_finite() && b.is_finite() && a >= 0. && b >= 0.;
        let max = data
            .iter()
            .filter(|(_, a, b)| valid(*a, *b))
            .fold(0_f64, |m, (_, a, b)| m.max(*a).max(*b));
        let rows = data
            .into_iter()
            .map(|(name, actual, target)| {
                Row::new(
                    name,
                    valid(actual, target).then_some(Bullet {
                        actual,
                        target,
                        max: if max == 0. { 1. } else { max },
                    }),
                )
            })
            .collect();
        SeriesChart::new(title, "Actual / target   ·   Line marks goal", rows)
    }
}
impl Mark for Bullet {
    fn summary(&self) -> String {
        format!("{} / {}", self.actual, self.target)
    }
    fn cells(&self) -> Vec<String> {
        vec![
            format!("Actual {}", self.actual),
            format!("Target {}", self.target),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, p: Plot<'_>) {
        let t = p.t;
        let h = t.spacing.s2;
        p.bar(c, 0., 1., h, t.palette.border_subtle);
        p.bar(c, 0., (self.actual / self.max) as f32, h, p.ink);
        let x = (self.target / self.max) as f32;
        let w = t.spacing.s1;
        c.fill_rect(
            Rect::new(p.x(x) - w / 2., p.r.y, w, p.r.height),
            t.palette.surface,
        );
        p.tick(c, x, t.palette.text);
    }
}
