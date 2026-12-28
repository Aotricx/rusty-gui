//! A heat trace and a two-colour stitch chart.
use super::*;

/// One scheduled point in a firing. Supply in increasing time order.
#[derive(Clone, Debug)]
pub struct KilnSample {
    /// Elapsed minutes.
    pub minute: u32,
    /// Scheduled temperature in degrees Celsius.
    pub target: i32,
    /// Measured temperature, absent ahead of the probe.
    pub actual: Option<i32>,
    /// Schedule phase in effect from this point.
    pub phase: String,
}
impl KilnSample {
    fn delta(&self) -> Option<i64> {
        Some(i64::from(self.actual?) - i64::from(self.target))
    }
    fn gap(&self) -> String {
        self.delta()
            .map_or_else(|| "—".into(), |v| format!("{v:+} °C"))
    }
}
fn clock(min: u32) -> String {
    format!("{}:{:02}", min / 60, min % 60)
}
face!(
    KilnCurve,
    KilnSample,
    Browse,
    "Review a firing up to the selected sample. Select the newest measurement for a live view."
);
impl KilnCurve {
    fn worst(&self) -> Option<&KilnSample> {
        self.readings[..=self.index]
            .iter()
            .filter(|v| v.actual.is_some())
            .max_by_key(|v| v.delta().unwrap_or_default().abs())
    }
    fn left(&self) -> u32 {
        self.readings.last().map_or(0, |end| {
            end.minute.saturating_sub(self.readings[self.index].minute)
        })
    }
    fn heat(&self) -> String {
        self.readings[self.index]
            .actual
            .map_or_else(|| "—".into(), |v| format!("{v} °C"))
    }
    fn window(&self) -> std::ops::Range<usize> {
        if self.large() || self.small() {
            0..self.readings.len()
        } else {
            self.index.saturating_sub(2)..(self.index + 3).min(self.readings.len())
        }
    }
    fn extent(&self) -> usize {
        self.readings
            .iter()
            .rposition(|v| v.actual.is_some())
            .map_or(0, |i| i + 1)
    }
}
impl Face for KilnCurve {
    fn summary(&self) -> String {
        let v = &self.readings[self.index];
        let worst = self.worst().map_or_else(String::new, |w| {
            format!("Largest drift {} at {}", w.gap(), clock(w.minute))
        });
        format!(
            "{}, {} elapsed, {}, target {} °C, {}, {} left. {worst}",
            v.phase,
            clock(v.minute),
            self.heat(),
            v.target,
            v.gap(),
            clock(self.left())
        )
    }
    fn refresh(&mut self) {
        self.state.drag = None;
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        self.picture = room(&self.card, ctx.theme);
        let n = self.extent();
        let inset = ctx.theme.spacing.s2;
        self.state.track = self.picture.inset(Insets::symmetric(inset, 0.));
        let summary = self.summary();
        self.state.bind(
            &mut self.controls,
            "Firing time",
            self.picture,
            (self.index, n),
            summary,
            ctx.theme,
        );
    }
    fn act(&mut self, a: Act) {
        let area = self.state.track;
        let window = self.window();
        let data = &self.readings;
        let n = self.extent();
        if let Some(i) = self
            .state
            .choice(a, self.controls.rect(0), self.index, n, |p| {
                let start = data[window.start].minute;
                let span = data[window.end - 1].minute.saturating_sub(start);
                let time = start.saturating_add(
                    (span as f32 * ((p.x - area.x) / area.width).clamp(0., 1.)).round() as u32,
                );
                window
                    .take_while(|i| *i < n)
                    .min_by_key(|&i| data[i].minute.abs_diff(time))
            })
        {
            self.index = i;
            self.change = Some(i);
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let r = self.picture;
        let v = &self.readings[self.index];
        let l = line(t);
        let ink = Tones::new(t, &self.card);
        let hot = ink.state.tint(crate::glance_color(t, 1), t);
        if self.small() {
            // The refractory lining grows brighter as the chamber heats up.
            let k = (v.actual.unwrap_or_default() as f32 / 1300.).clamp(0., 1.);
            let radius = (r.width * 0.48).min((r.height - l) * 0.50);
            let o = Point::new(r.center().x, r.y + radius);
            let ember = tone(ink, 7, 0.54).mix(tone(ink, 3, 0.88), k * k);
            crate::widgets::glance::home_parts::light(
                c,
                self.card.bounds(),
                t.radii.xxl,
                o,
                Point::new(radius * 1.65, radius * 1.65),
                ember,
                0.58 * k,
            );
            c.fill_circle(o, radius, ink.night());
            c.fill_circle(o, radius * 0.9, ink.night().mix(ember, k));
            for i in 0..12 {
                let a = TAU * i as f32 / 12.;
                let wall =
                    |d: f32| Point::new(o.x + a.cos() * radius * d, o.y + a.sin() * radius * d);
                c.draw_line(
                    wall(0.74),
                    wall(0.91),
                    t.input_border_width(),
                    ink.night().with_alpha(0.55),
                );
            }
            band(
                c,
                o,
                radius * 0.76,
                s.s1,
                [0., 1.],
                ink.night().mix(tone(ink, 3, 0.93), k),
            );

            c.fill_circle(o, radius * 0.74, ink.night().mix(ember, k * 0.24));
            crate::widgets::glance::home_parts::light(
                c,
                r,
                t.radii.lg,
                Point::new(o.x, o.y + radius * 0.52),
                Point::new(radius * 0.85, radius * 0.42),
                ember,
                k * 0.65,
            );
            let inside = Rect::new(
                o.x - radius * 0.71,
                o.y - radius * 0.5,
                radius * 1.42,
                radius,
            );
            text(
                c,
                t,
                inside,
                &self.heat(),
                (
                    if radius > s.s5 * 2. {
                        t.type_scale.copy_lg
                    } else {
                        t.type_scale.label
                    },
                    FontWeight::SemiBold,
                ),
                ink.white(),
                0.5,
            );
            note(c, bottom(r, l), &format!("{} vs goal", v.gap()), t, 0.5);
            return;
        }
        let big = self.large();
        let head = top(r, if big { l * 2.5 } else { l * 2. });
        strong(c, left(head, r.width * 0.53), &self.heat(), t, 0.);
        let beside = right(head, r.width * 0.46);
        note(c, top(beside, l), &format!("Goal {}°", v.target), t, 1.);
        strong(c, bottom(beside, head.height - l), &v.gap(), t, 1.);
        let all = &self.readings;
        let std::ops::Range { start, end } = self.window();
        let slice = &all[start..end];
        let mut low = v.target;
        let mut high = v.target;
        for (i, item) in slice.iter().enumerate() {
            let seen = item
                .actual
                .filter(|_| start + i <= self.index)
                .unwrap_or(item.target);
            low = low.min(item.target).min(seen);
            high = high.max(item.target).max(seen);
        }
        let bottom_space = if big { l * 3. + s.s3 } else { l };
        let chart = Rect::new(
            r.x + s.s2,
            head.bottom() + s.s2,
            r.width - s.s4,
            (r.bottom() - head.bottom() - bottom_space - s.s4).max(0.),
        );
        let x = |item: &KilnSample| {
            chart.x
                + chart.width * item.minute.saturating_sub(all[start].minute) as f32
                    / all[end - 1].minute.saturating_sub(all[start].minute).max(1) as f32
        };
        let y = |temp: i32| {
            chart.bottom()
                - chart.height
                    * ((f64::from(temp) - f64::from(low))
                        / (f64::from(high) - f64::from(low)).max(1.)) as f32
        };
        let pt = |a: &KilnSample, temp| Point::new(x(a), y(temp));
        if big {
            for (i, a) in all.iter().enumerate() {
                if i == 0 || a.phase != all[i - 1].phase {
                    c.draw_line(
                        Point::new(x(a), chart.y),
                        Point::new(x(a), chart.bottom()),
                        t.border_width(),
                        p.border,
                    );
                }
            }
        }
        for (i, pair) in slice.windows(2).enumerate() {
            let (a, b) = (&pair[0], &pair[1]);
            let length = (x(b) - x(a)).hypot(y(b.target) - y(a.target));
            let n = (length / s.s2).ceil().max(1.);
            let dash = |k: f32| {
                Point::new(
                    x(a) + (x(b) - x(a)) * k,
                    y(a.target) + (y(b.target) - y(a.target)) * k,
                )
            };
            for j in 0..n as usize {
                c.draw_line(
                    dash(j as f32 / n),
                    dash((j as f32 + 0.5) / n),
                    t.input_border_width(),
                    p.muted,
                );
            }
            if start + i < self.index {
                if let (Some(ta), Some(tb)) = (a.actual, b.actual) {
                    c.fill_polygon(
                        &[
                            pt(a, ta),
                            pt(b, tb),
                            Point::new(x(b), chart.bottom()),
                            Point::new(x(a), chart.bottom()),
                        ],
                        hot.with_alpha(0.14),
                    );
                    c.draw_line(pt(a, ta), pt(b, tb), s.s1, hot);
                }
            }
        }
        if big {
            if let Some(w) = self.worst() {
                if let Some(actual) = w.actual {
                    c.draw_line(pt(w, w.target), pt(w, actual), s.s0_5, p.text);
                    c.fill_circle(pt(w, actual), s.s1, p.text);
                }
                note(
                    c,
                    bottom(r, l),
                    &format!("Peak drift {} at {}", w.gap(), clock(w.minute)),
                    t,
                    0.,
                );
            }
            let mut phases = Vec::new();
            for a in all {
                if phases.last().copied() != Some(&a.phase) {
                    phases.push(&a.phase);
                }
            }
            let strip = Rect::new(r.x, chart.bottom() + s.s2, r.width, l + s.s1);
            let total: f32 = phases
                .iter()
                .map(|name| font::measure_text(name, t.type_scale.label, FontWeight::Medium).width)
                .sum();
            let mut cursor = strip.x;
            for (j, name) in phases.iter().enumerate() {
                let width = font::measure_text(name, t.type_scale.label, FontWeight::Medium).width;
                let extra = (strip.width - total).max(0.) / phases.len() as f32;
                let b = if total <= strip.width {
                    let cell = Rect::new(cursor, strip.y, width + extra, strip.height);
                    cursor = cell.right();
                    cell
                } else {
                    column(strip, j, phases.len(), s.s0_5)
                };
                if *name == &v.phase {
                    c.fill_rounded_rect(b, CornerRadii::all(t.radii.sm), hot.with_alpha(0.18));
                }
                text(
                    c,
                    t,
                    b,
                    name,
                    (t.type_scale.label, FontWeight::Medium),
                    p.text,
                    0.5,
                );
            }
        }
        c.draw_line(
            Point::new(x(v), chart.y),
            Point::new(x(v), chart.bottom()),
            t.border_width(),
            p.text,
        );
        if let Some(temp) = v.actual {
            c.fill_circle(pt(v, temp), s.s2, hot);
            c.fill_circle(pt(v, temp), s.s1, p.surface);
        }
        let footer = if big {
            top(bottom(r, 2. * l), l)
        } else {
            bottom(r, l)
        };
        note(
            c,
            left(footer, r.width * 0.46),
            &format!("{} elapsed", clock(v.minute)),
            t,
            0.,
        );
        note(
            c,
            right(footer, r.width * 0.54),
            &format!("{} left", clock(self.left())),
            t,
            1.,
        );
    }
}

/// A row from left to right. Supply the chart from the bottom up.
#[derive(Clone, Debug)]
pub struct KnitRow {
    /// True for contrast yarn, false for base yarn.
    pub contrast: Vec<bool>,
    /// Stitches already worked from the left edge.
    pub worked: usize,
    /// Number of stitches per repeated motif, if any.
    pub repeat: Option<usize>,
}
impl KnitRow {
    fn run(&self) -> String {
        let Some(&on) = self.contrast.get(self.worked) else {
            return "Row done".into();
        };
        let n = self.contrast[self.worked..]
            .iter()
            .take_while(|&&v| v == on)
            .count();
        format!("{n} {}", if on { "contrast" } else { "base" })
    }
}
face!(
    KnitGuide,
    KnitRow,
    String,
    "Follow a colour chart from the current stitch to the next repeat."
);
impl Face for KnitGuide {
    fn summary(&self) -> String {
        let v = &self.readings[self.index];
        let runs = v
            .contrast
            .chunk_by(|a, b| a == b)
            .map(|run| format!("{} {}", run.len(), if run[0] { "contrast" } else { "base" }))
            .collect::<Vec<_>>();
        format!(
            "Row {} of {}, {} until change. {}",
            self.index + 1,
            self.readings.len(),
            v.run(),
            runs.join(", ")
        )
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        self.picture = room(&self.card, t);
        self.state = self.readings[self.index].run();
        if self.live() && self.readings.len() > 1 {
            let b = if self.small() {
                self.picture
            } else {
                right(
                    bottom(self.picture, t.control_heights.touch),
                    self.picture.width * 0.45,
                )
            };
            self.controls.add(0, b, "Next row", Deed::Press, true);
        }
    }
    fn act(&mut self, a: Act) {
        if let Act::Press(0) = a {
            self.index = (self.index + 1) % self.readings.len();
            self.change = Some(self.index);
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let ink = Tones::new(t, &self.card);
        let mut r = self.picture;
        let l = line(t);
        let v = &self.readings[self.index];
        let n = self.readings.len();
        let count = if self.small() {
            1
        } else if self.large() {
            n
        } else {
            3.min(n)
        };
        let start = self.index.saturating_sub(count / 2).min(n - count);
        let rows = &self.readings[start..start + count];
        let cols = rows
            .iter()
            .map(|v| v.contrast.len())
            .max()
            .unwrap_or_default()
            .max(1);
        let label = format!("Row {} / {n}", self.index + 1);
        if self.small() {
            note(c, top(r, l), &label, t, 0.5);
            strong(c, bottom(r, r.height * 0.35), &self.state, t, 0.5);
            r = Rect::new(r.x, r.y + l, r.width, r.height * 0.65 - l);
        } else {
            let b = self.controls.rect(0);
            if !b.is_empty() {
                strong(
                    c,
                    left(bottom(r, b.height), r.width * 0.53),
                    &self.state,
                    t,
                    0.,
                );
                button(c, b, "Next row", t);
                r.height -= b.height + s.s1;
            }
            if self.large() {
                strong(c, top(r, l * 1.7), &self.name, t, 0.);
                r.y += l * 1.7;
                r.height -= l * 1.7;
            }
            note(c, left(top(r, l), r.width * 0.5), &label, t, 0.);
            note(
                c,
                right(top(r, l), r.width * 0.5),
                &format!("{} stitches", v.contrast.len()),
                t,
                1.,
            );
            r.y += l + s.s2;
            r.height -= l + s.s2;
        }
        let bracket = self.large() && v.repeat.is_some_and(|a| a > 0);
        if bracket {
            r.height -= l + s.s1;
        }
        let dx = (r.width / cols as f32).min(r.height / count as f32);
        let dy = (r.height / count as f32).min(if self.small() { 2.5 * dx } else { 1.35 * dx });
        let x0 = r.center().x - dx * cols as f32 * 0.5;
        if bracket {
            let group = v.repeat.unwrap_or(cols);
            for j in (0..v.contrast.len()).step_by(group) {
                let x = x0 + j as f32 * dx + s.s0_5;
                let end = x0 + j.saturating_add(group).min(v.contrast.len()) as f32 * dx - s.s0_5;
                let y = r.center().y + dy * count as f32 * 0.5 + s.s1;
                c.draw_line(
                    Point::new(x, y),
                    Point::new(end, y),
                    t.input_border_width(),
                    p.muted,
                );
                for x in [x, end] {
                    c.draw_line(
                        Point::new(x, y),
                        Point::new(x, y - s.s1),
                        t.input_border_width(),
                        p.muted,
                    );
                }
                if end - x > l * 3. {
                    note(
                        c,
                        Rect::new(x, y, end - x, l),
                        &format!("× {}", (j.saturating_add(group).min(v.contrast.len())) - j),
                        t,
                        0.5,
                    );
                }
            }
        }
        let yarn = [
            tone(ink, 6, if ink.dark { 0.7 } else { 0.5 }),
            tone(ink, 3, if ink.dark { 0.9 } else { 0.66 }),
        ];
        for (i, row) in rows.iter().enumerate() {
            let y = r.center().y + ((count - 1) as f32 * 0.5 - i as f32) * dy;
            let active = i + start == self.index;
            if active {
                let band = Rect::new(x0, y - dy * 0.5, cols as f32 * dx, dy);
                c.fill_rounded_rect(band, CornerRadii::all(t.radii.xs), p.selected);
            }
            for (j, &on) in row.contrast.iter().enumerate() {
                let x = x0 + (j as f32 + 0.5) * dx;
                let done = i + start < self.index || active && j < row.worked;
                let color = yarn[usize::from(on)].mix(
                    p.surface,
                    if done {
                        0.65
                    } else if active {
                        0.
                    } else {
                        0.27
                    },
                );
                for side in [-1., 1.] {
                    let a = Point::new(x + dx * 0.30 * side, y - dy * 0.30);
                    let b = Point::new(x + dx * 0.06 * side, y + dy * 0.28);
                    c.draw_line(a, b, dx * 0.37, color.mix(ink.night(), 0.25));
                    c.draw_line(a, b, dx * 0.25, color);
                }
                if on {
                    c.fill_circle(Point::new(x, y - dy * 0.27), dx * 0.10, color);
                }
                if active && j == row.worked {
                    c.draw_line(
                        Point::new(x - dx * 0.36, y + dy * 0.46),
                        Point::new(x + dx * 0.36, y + dy * 0.46),
                        s.s0_5,
                        p.text,
                    );
                }
            }
        }
    }
}
