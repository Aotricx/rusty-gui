use super::*;
use std::collections::HashMap;
pub(super) struct Flow {
    pub(super) color: usize,
    from: String,
    to: String,
    amount: f64,
}
impl Mark for Flow {
    fn flow(&self) -> Option<&Flow> {
        Some(self)
    }
    fn summary(&self, f: &Numbers) -> String {
        f.value(self.amount)
    }
    fn fields(&self, f: &Numbers) -> Vec<(&'static str, String)> {
        vec![
            ("From", self.from.clone()),
            ("To", self.to.clone()),
            ("Amount", f.value(self.amount)),
        ]
    }
    fn draw(&self, _: &mut Canvas<'_>, _: Plot<'_>) {}
}
impl SeriesChart {
    /// A two-column Sankey diagram. Each row names the source, destination and amount.
    /// Ribbons on the current page share a scale. Negative or nonfinite amounts are missing.
    pub fn flows<A: Into<String>, B: Into<String>>(
        title: impl Into<String>,
        data: impl IntoIterator<Item = (A, B, f64)>,
    ) -> Self {
        let mut colors = HashMap::new();
        let rows = data
            .into_iter()
            .map(|(a, b, amount)| {
                let (from, to) = (a.into(), b.into());
                let next = colors.len();
                let color = *colors.entry(from.clone()).or_insert(next);
                Row::new(
                    format!("{from} → {to}"),
                    (amount.is_finite() && amount >= 0.).then_some(Flow {
                        from,
                        to,
                        amount,
                        color,
                    }),
                )
            })
            .collect();
        let mut chart = Self::new(
            title,
            "From   →   To    ·    Select a route to trace it",
            rows,
        );
        chart.ribbons = Some(Rect::ZERO);
        if chart.rows.len() >= 12 {
            let amount = |row: &Row| {
                row.mark
                    .as_ref()
                    .and_then(|m| m.flow())
                    .map_or(-1., |f| f.amount)
            };
            chart.rows.sort_by(|a, b| amount(b).total_cmp(&amount(a)));
            chart.preview = true;
        }
        chart
    }

    pub(super) fn draw_flows(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, area: Rect) {
        let t = ctx.theme;
        let s = t.spacing;
        let edges: Vec<_> = self
            .page()
            .filter(|&i| !self.rows[i].hidden)
            .filter_map(|i| Some((i, self.rows[i].mark.as_ref()?.flow()?)))
            .collect();
        let max = edges.iter().fold(0_f64, |m, (_, f)| m.max(f.amount));
        if max == 0. {
            return;
        }
        let total: f64 = edges.iter().map(|(_, f)| f.amount / max).sum();
        let gap = font::line_height(t.type_scale.label) + s.s1;
        let unit = (area.height - gap * edges.len() as f32).max(0.);
        let width = (area.width / 4.).min(s.s8 * 3.);
        let bar = s.s1_5;
        let left = area.x + width;
        let right = area.right() - width;
        let depth = |f: &Flow| unit * (f.amount / max / total) as f32;
        // Keep first appearance order, and stack each route at both ends.
        let mut side = |source: bool| {
            let mut keys = HashMap::new();
            let mut groups: Vec<(&str, f32)> = vec![];
            let mut offsets = vec![];
            for (_, f) in &edges {
                let name = if source {
                    f.from.as_str()
                } else {
                    f.to.as_str()
                };
                let index = *keys.entry(name).or_insert_with(|| {
                    groups.push((name, 0.));
                    groups.len() - 1
                });
                offsets.push((index, groups[index].1));
                groups[index].1 += depth(f);
            }
            let step = (area.height - unit) / groups.len() as f32;
            let mut y = area.y;
            let mut top = vec![];
            for (name, h) in groups {
                let mid = y + (h + step) / 2.;
                top.push(mid - h / 2.);
                let x = if source { left - bar } else { right };
                c.fill_rect(Rect::new(x, mid - h / 2., bar, h), t.palette.muted);
                let rect = Rect::new(
                    if source { area.x } else { right + bar + s.s1 },
                    mid - gap / 2.,
                    width - bar - s.s1,
                    gap,
                );
                label(c, rect, name, t.type_scale.label, t.palette.text, true);
                y += h + step;
            }
            offsets
                .into_iter()
                .map(|(i, d)| (i, top[i] + d))
                .collect::<Vec<_>>()
        };
        let starts = side(true);
        let ends = side(false);
        let selected = match self.down.or(self.hover) {
            Some(Hit::Row(i)) => Some(i),
            _ if self.chosen || ctx.is_focus_visible(self.id()) => Some(self.current),
            _ => None,
        };
        for active in [false, true] {
            for (j, (i, f)) in edges.iter().enumerate() {
                if (Some(*i) == selected) != active || f.amount == 0. {
                    continue;
                }
                let (_, a) = starts[j];
                let (_, b) = ends[j];
                let h = depth(f);
                let curve = |k: usize, d: f32| {
                    let u = k as f32 / 24.;
                    Point::new(
                        left + (right - left) * u,
                        a + (b - a) * u * u * (3. - 2. * u) + d,
                    )
                };
                let points: Vec<_> = (0..=24)
                    .map(|k| curve(k, 0.))
                    .chain((0..=24).rev().map(|k| curve(k, h)))
                    .collect();
                let ink = if active {
                    t.palette.accent_ink
                } else {
                    data_color(t, f.color).with_alpha(if selected.is_some() { 0.25 } else { 0.85 })
                };
                c.fill_polygon(&points, ink);
            }
        }
    }
}
