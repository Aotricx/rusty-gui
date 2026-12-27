use super::*;
struct Stage {
    count: u64,
    start: u64,
    previous: u64,
    max: u64,
    digits: usize,
}
impl SeriesChart {
    /// A centered funnel in process order. Each stage shows its share of the first.
    /// Zero denominators have no conversion rate. Growth between steps is allowed.
    pub fn funnel<N: Into<String>>(
        title: impl Into<String>,
        data: impl IntoIterator<Item = (N, u64)>,
    ) -> SeriesChart {
        let data: Vec<_> = data.into_iter().collect();
        let start = data.first().map_or(0, |v| v.1);
        let max = data.iter().map(|v| v.1).max().unwrap_or(0).max(1);
        let digits = usize::from(data.iter().enumerate().any(|(i, (_, v))| {
            u128::from(*v) * 100 < u128::from(start.max(data[i.saturating_sub(1)].1))
        }));
        let mut previous = start;
        let rows = data
            .into_iter()
            .map(|(name, count)| {
                let stage = Stage {
                    count,
                    start,
                    previous,
                    max,
                    digits,
                };
                previous = count;
                Row::new(name, Some(stage))
            })
            .collect();
        let mut chart = Self::new(title, "Count   ·   Share of first stage", rows);
        chart.note_width = true;
        chart
    }
}
impl Stage {
    fn rate(&self, base: u64, f: &Numbers) -> String {
        if base == 0 {
            "—".into()
        } else if f.csv {
            format!("{}%", 100. * self.count as f64 / base as f64)
        } else {
            format!(
                "{}%",
                super::super::write_number(
                    100. * self.count as f64 / base as f64,
                    self.digits,
                    f.signs
                        .unwrap_or_else(|| crate::locale::current().separators)
                )
            )
        }
    }
}
impl Mark for Stage {
    fn note(&self, f: &Numbers) -> String {
        let delta = self.count.abs_diff(self.previous);
        if delta == 0 {
            return String::new();
        }
        format!(
            "{} {}",
            f.value(delta as f64),
            if self.count < self.previous {
                "lost"
            } else {
                "added"
            }
        )
    }
    fn summary(&self, f: &Numbers) -> String {
        format!(
            "{}   ·   {}",
            f.value(self.count as f64),
            self.rate(self.start, f)
        )
    }
    fn fields(&self, f: &Numbers) -> Vec<(&'static str, String)> {
        vec![
            (
                "Count",
                if f.csv {
                    self.count.to_string()
                } else {
                    f.value(self.count as f64)
                },
            ),
            ("Share of start", self.rate(self.start, f)),
            ("Share of previous", self.rate(self.previous, f)),
            (
                "",
                if self.count == self.previous {
                    "No change".into()
                } else {
                    self.note(f)
                },
            ),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, p: Plot<'_>) {
        let half = self.count as f32 / self.max as f32 * 0.5;
        let prior = self.previous as f32 / self.max as f32 * 0.5;
        let h = p.t.spacing.s4.min(p.r.height);
        p.bar(c, 0.5 - prior, 0.5 + prior, h, p.t.palette.border_subtle);
        p.bar(c, 0.5 - half, 0.5 + half, h, p.ink);
    }
}
