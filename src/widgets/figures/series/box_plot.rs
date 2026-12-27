use super::*;
struct Spread {
    five: [f64; 5],
    scale: Scale,
    n: usize,
}
impl SeriesChart {
    /// Box plots with minimum and maximum whiskers and linearly interpolated quartiles.
    /// Nonfinite observations are omitted. Empty groups retain their row.
    pub fn box_plot<N: Into<String>>(
        title: impl Into<String>,
        data: impl IntoIterator<Item = (N, Vec<f64>)>,
    ) -> Self {
        let data: Vec<_> = data.into_iter().collect();
        let scale = Scale::new(data.iter().flat_map(|(_, v)| v.iter().copied()));
        let rows = data
            .into_iter()
            .map(|(name, mut v)| {
                v.retain(|x| x.is_finite());
                v.sort_unstable_by(f64::total_cmp);
                let n = v.len();
                let summary = (!v.is_empty()).then(|| {
                    let five = std::array::from_fn(|i| {
                        let index = (n - 1) * i;
                        let at = index / 4;
                        let frac = (index % 4) as f64 / 4.;
                        v[at] * (1. - frac) + v[(at + 1).min(n - 1)] * frac
                    });
                    Spread { five, scale, n }
                });
                Row::new(name, summary)
            })
            .collect();
        Self::new(title, "Box: middle half   ·   Line: median", rows)
    }
}
impl Mark for Spread {
    fn summary(&self, f: &Numbers) -> String {
        format!(
            "{} – {}   ·   {}",
            f.value(self.five[0]),
            f.value(self.five[4]),
            f.value(self.five[2])
        )
    }
    fn cells(&self, f: &Numbers) -> Vec<String> {
        let mut values: Vec<_> = [
            "Minimum",
            "Lower quartile",
            "Median",
            "Upper quartile",
            "Maximum",
        ]
        .into_iter()
        .zip(self.five)
        .map(|(k, v)| format!("{k} {}", f.value(v)))
        .collect();
        values.push(format!("Samples {}", f.number(self.n as f64)));
        values
    }
    fn draw(&self, c: &mut Canvas<'_>, p: Plot<'_>) {
        let [lo, a, m, b, hi] = self.five.map(|v| self.scale.at(v));
        let t = p.t;
        let s = t.spacing;
        p.bar(c, lo, hi, s.s0_5, t.palette.muted);
        let h = p.r.height.min(s.s4);
        for x in [lo, hi] {
            c.fill_rect(
                Rect::new(
                    p.x(x) - t.border_width(),
                    p.r.center().y - h / 3.,
                    s.s0_5,
                    h * 2. / 3.,
                ),
                t.palette.muted,
            );
        }
        p.bar(c, a, b, h, p.ink);
        p.tick(c, m, t.palette.text);
    }
}
