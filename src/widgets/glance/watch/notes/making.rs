//! A heat trace and a two-colour stitch chart.
use super::*;

/// One observation during a firing. Supply samples in elapsed time order.
#[derive(Clone, Copy, Debug)]
pub struct KilnSample {
    /// Elapsed minutes.
    pub minute: u32,
    /// Planned temperature in degrees Celsius.
    pub target: i32,
    /// Measured temperature in degrees Celsius.
    pub actual: i32,
}
notebook!(
    KilnCurve,
    KilnSample,
    "Step along a firing curve to compare target and measured temperatures."
);
impl Subject for KilnSample {
    fn page(&self, _: &[Self], _: usize, _: bool) -> Page {
        Page {
            headline: format!("{} °C", self.actual),
            caption: format!("Target {} °C", self.target),
            detail: format!(
                "{} h {:02} min · {:+} °C from target",
                self.minute / 60,
                self.minute % 60,
                i64::from(self.actual) - i64::from(self.target)
            ),
            action: "Next reading",
            icon: IconName::ChevronRight,
        }
    }
    fn picture(
        &self,
        all: &[Self],
        _: usize,
        _: bool,
        f: &mut Field<'_, '_>,
        ink: Tones<'_>,
        size: GlanceSize,
    ) {
        let mut low = self.actual;
        let mut high = self.actual;
        let mut start = self.minute;
        let mut end = self.minute;
        for v in all {
            low = low.min(v.target).min(v.actual);
            high = high.max(v.target).max(v.actual);
            start = start.min(v.minute);
            end = end.max(v.minute);
        }
        let x = |v: &Self| -65. + 130. * (v.minute - start) as f32 / (end - start).max(1) as f32;
        let y = |temp: i32| {
            90. - 80.
                * ((f64::from(temp) - f64::from(low)) / (f64::from(high) - f64::from(low)).max(1.))
                    as f32
        };
        let hot = ink.state.tint(crate::glance_color(ink.t, 1), ink.t);
        let goal = ink.t.palette.muted;
        if size != GlanceSize::Small {
            for j in 0..=4 {
                let y = 10. + 20. * j as f32;
                f.line((-65., y), (65., y), 0.6, goal.with_alpha(0.25));
            }
        }
        for pair in all.windows(2) {
            let [a, b] = [pair[0], pair[1]];
            let (l, r) = (x(&a), x(&b));
            let (from, to) = (y(a.actual), y(b.actual));
            f.poly(
                &[(l, from), (r, to), (r, 91.), (l, 91.)],
                hot.with_alpha(0.13),
            );
            let point = |u: f32| {
                (
                    l + (r - l) * u,
                    y(a.target) + (y(b.target) - y(a.target)) * u,
                )
            };
            let steps = ((r - l).hypot(y(b.target) - y(a.target)) / 6.)
                .ceil()
                .max(1.);
            for i in 0..steps as usize {
                f.line(
                    point(i as f32 / steps),
                    point((i as f32 + 0.5) / steps),
                    1.4,
                    goal,
                );
            }
            f.line((l, from), (r, to), 2.6, hot);
        }
        let at = x(self);
        f.line((at, 4.), (at, 95.), 1., goal);
        f.dot(at, y(self.target), 3., goal);
        f.light((at, y(self.actual)), [16., 16.], hot, 0.5);
        f.dot(at, y(self.actual), 5., hot);
        f.dot(at, y(self.actual), 2.4, ink.t.palette.surface);
    }
}

/// A row in a two-colour repeat. Supply rows from the bottom up.
#[derive(Clone, Debug)]
pub struct KnitRow {
    /// From left to right on the chart, true for contrast yarn and false for base yarn.
    pub contrast: Vec<bool>,
}
notebook!(
    KnitGuide,
    KnitRow,
    "Follow the rows of a two-colour knitting repeat."
);
impl Subject for KnitRow {
    fn description(&self, p: &Page) -> String {
        let yarn = p.detail.replace('B', " base").replace('C', " contrast");
        spoken([p.headline.as_str(), &p.caption, &yarn])
    }
    fn page(&self, all: &[Self], index: usize, _: bool) -> Page {
        let mut runs = Vec::new();
        for run in self.contrast.chunk_by(|a, b| a == b) {
            let yarn = if run[0] { "C" } else { "B" };
            runs.push(format!("{}{yarn}", run.len()));
        }
        Page {
            headline: format!("Row {} of {}", index + 1, all.len()),
            caption: format!("{} stitches", self.contrast.len()),
            detail: runs.join(" · "),
            action: "Next row",
            icon: IconName::ChevronRight,
        }
    }
    fn picture(
        &self,
        all: &[Self],
        index: usize,
        _: bool,
        f: &mut Field<'_, '_>,
        ink: Tones<'_>,
        size: GlanceSize,
    ) {
        let n: usize = if size == GlanceSize::Small { 3 } else { 7 };
        let start = index.saturating_sub(n / 2).min(all.len().saturating_sub(n));
        let rows = &all[start..all.len().min(start + n)];
        let cols = rows
            .iter()
            .map(|r| r.contrast.len())
            .max()
            .unwrap_or_default()
            .max(1);
        let dx = (116. / cols as f32).min(90. / rows.len() as f32);
        let dy = (90. / rows.len() as f32).min(dx * 1.3);
        let base = tone(ink, 6, if ink.dark { 0.64 } else { 0.49 });
        let accent = tone(ink, 3, if ink.dark { 0.91 } else { 0.67 });
        for (i, row) in rows.iter().enumerate() {
            let y = 50. + ((rows.len() - 1) as f32 * 0.5 - i as f32) * dy;
            if i + start == index {
                f.poly(
                    &[(-71., y - 4.), (-63., y), (-71., y + 4.)],
                    ink.t.palette.text,
                );
                f.poly(
                    &[(71., y - 4.), (63., y), (71., y + 4.)],
                    ink.t.palette.text,
                );
            }
            for (j, &on) in row.contrast.iter().enumerate() {
                let x = (j as f32 - (row.contrast.len() - 1) as f32 * 0.5) * dx;
                let yarn = if on { accent } else { base };
                for side in [-1., 1.] {
                    let a = (x + side * dx * 0.32, y - dy * 0.35);
                    let b = (x + side * dx * 0.07, y + dy * 0.32);
                    f.line(a, b, dx * 0.38, yarn.mix(ink.night(), 0.23));
                    f.line(a, b, dx * 0.26, yarn);
                }
                if on {
                    f.dot(x, y - dy * 0.28, dx * 0.11, accent);
                }
            }
        }
    }
}
