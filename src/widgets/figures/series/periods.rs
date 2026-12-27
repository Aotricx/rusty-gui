use super::*;
struct Pair {
    a: f64,
    b: f64,
    scale: Scale,
}
impl SeriesChart {
    /// Links the earlier (open) and later (solid) readings on the same axis.
    pub fn periods<N: Into<String>>(
        title: impl Into<String>,
        [before, after]: [&str; 2],
        rows: impl IntoIterator<Item = (N, f64, f64)>,
    ) -> Self {
        let rows: Vec<_> = rows.into_iter().collect();
        let scale = Scale::new(
            rows.iter()
                .filter(|(_, a, b)| a.is_finite() && b.is_finite())
                .flat_map(|(_, a, b)| [*a, *b]),
        );
        let rows = rows
            .into_iter()
            .map(|(name, a, b)| {
                Row::new(
                    name,
                    (a.is_finite() && b.is_finite()).then_some(Pair { a, b, scale }),
                )
            })
            .collect();
        let mut chart = Self::new(
            title,
            format!("{before} (open)   →   {after} (solid)"),
            rows,
        );
        chart.note_width = true;
        chart
    }
}
impl Mark for Pair {
    fn summary(&self, f: &Numbers) -> String {
        format!("{} → {}", f.value(self.a), f.value(self.b))
    }
    fn note(&self, f: &Numbers) -> String {
        f.signed(self.b - self.a)
    }
    fn cells(&self, f: &Numbers) -> Vec<String> {
        vec![
            format!("Earlier {}", f.value(self.a)),
            format!("Later {}", f.value(self.b)),
            format!("Change {}", self.note(f)),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, p: Plot<'_>) {
        let (a, b) = (self.scale.at(self.a), self.scale.at(self.b));
        let s = p.t.spacing;
        // Separate close readings vertically without moving them along the scale.
        let offset = if (p.x(a) - p.x(b)).abs() < s.s3 && a != b {
            s.s1_5.min((p.r.height / 2. - s.s1_5).max(0.))
        } else {
            0.
        };
        let start = Point::new(p.x(a), p.r.center().y - offset);
        let end = Point::new(p.x(b), p.r.center().y + offset);
        p.bar(c, 0., 1., p.t.border_width(), p.t.palette.border_subtle);
        c.draw_line(start, end, s.s1, p.ink);
        c.fill_circle(start, s.s1_5, p.t.palette.muted);
        c.fill_circle(start, s.s1, p.t.palette.surface);
        c.fill_circle(end, if a == b { s.s0_5 } else { s.s1_5 }, p.ink);
    }
}
