use super::*;

const BANDS: [&str; 5] = ["60 Hz", "250 Hz", "1 kHz", "4 kHz", "12 kHz"];
instrument!(
    GraphicEq,
    "Equalizer",
    "Bend a five-band equalizer. Small controls the presence of the midrange.",
    ([i8; 5], usize),
    ([0; 5], 2)
);
impl GraphicEq {
    /// Set gains in decibels from bass to treble, limited to ±12.
    #[must_use]
    pub fn with_gains(mut self, gains: [i8; 5]) -> Self {
        self.data.0 = gains.map(|g| g.clamp(-12, 12));
        self
    }
    /// Decibels at 60, 250, 1000, 4000 and 12000 Hz.
    pub fn gains(&self) -> [i8; 5] {
        self.data.0
    }
    fn reading(&self) -> String {
        let i = if self.panel.small() { 2 } else { self.data.1 };
        format!("{}  {:+} dB", BANDS[i], self.data.0[i])
    }
    fn arrange(&mut self, t: &Theme) {
        let f = &mut self.panel;
        let slim = f.area.width < 5. * t.control_heights.touch + 4. * t.spacing.touch_gap;
        for (i, name) in BANDS.iter().enumerate() {
            if f.small() && i != 2 {
                continue;
            }
            let r = if f.small() {
                f.area
            } else if slim {
                if i % 2 != 0 {
                    continue;
                }
                column(f.area, i / 2, 3, t.spacing.touch_gap)
            } else {
                column(f.area, i, 5, t.spacing.touch_gap)
            };
            let v = self.data.0[i] as i32;
            f.value(i, r, name, [v, -12, 12], format!("{v} dB"));
        }
    }
    fn play(&mut self, a: Act) {
        let i = key(a);
        let r = self.panel.rect(i);
        self.data.1 = i;
        self.data.0[i] = amount(a, self.data.0[i] as i32, -12, 12, |p| {
            let y = (p.y - r.y) / r.height;
            if self.panel.small() {
                (0.87 - y) / 0.74
            } else {
                (0.72 - y) / 0.58
            }
        }) as i8;
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;
        let r = f.area;
        let p = &t.palette;
        let (mid, range, floor) = if f.small() {
            (0.5, 0.37, 0.94)
        } else {
            (0.43, 0.29, 0.81)
        };
        for j in -2..=2 {
            let y = mid + range * 0.5 * j as f32;
            c.draw_line(
                at(r, 0., y),
                at(r, 1., y),
                t.border_width(),
                if j == 0 { p.field_edge } else { p.border },
            );
        }
        let node = |i: usize| {
            let band = if f.small() {
                column(r, i, 5, 0.)
            } else {
                f.rect(i)
            };
            at(band, 0.5, mid - self.data.0[i] as f32 * range / 12.)
        };
        let mut prev = at(r, 0., mid);
        for i in 0..=5 {
            if i < 5 && !f.small() && !f.keys.has(i) {
                continue;
            }
            let end = if i == 5 { at(r, 1., mid) } else { node(i) };
            let color = glance_color(t, i.min(4));
            let mut shade = [prev; 15];
            let mut a = prev;
            for (j, point) in shade.iter_mut().enumerate().take(13).skip(1) {
                let x = j as f32 / 12.;
                let b = Point::new(
                    prev.x + x * (end.x - prev.x),
                    prev.y + x * x * (3. - 2. * x) * (end.y - prev.y),
                );
                *point = b;
                c.draw_line(a, b, t.spacing.s0_5, color);
                a = b;
            }
            let floor = at(r, 0., floor).y;
            shade[13] = Point::new(end.x, floor);
            shade[14] = Point::new(prev.x, floor);
            c.fill_polygon(&shade, color.with_alpha(0.16));
            prev = end;
        }
        for (i, name) in BANDS.iter().enumerate() {
            if !f.keys.has(i) {
                continue;
            }
            let o = node(i);
            let col = glance_color(t, i);
            c.fill_circle(o, t.spacing.s3, col);
            c.fill_circle(o, t.spacing.s1_5, p.surface);
            if f.large() {
                caption(
                    c,
                    section(f.rect(i), 0., 0., 1., 0.1),
                    &format!("{:+}", self.data.0[i]),
                    t,
                    p.text,
                );
            }
            if !f.small() {
                caption(c, section(f.rect(i), 0., 0.82, 1., 0.18), name, t, p.text);
            }
        }
    }
}

const STAGES: [&str; 4] = ["Attack", "Decay", "Sustain", "Release"];
instrument!(
    AmpEnvelope,
    "Envelope",
    "Shape attack, decay, sustain and release. The three time stages use milliseconds.",
    ([u16; 4], usize),
    ([160, 320, 60, 480], 0)
);
impl AmpEnvelope {
    /// Attack and decay in ms, sustain in percent, release in ms.
    pub fn stages(&self) -> [u16; 4] {
        self.data.0
    }
    /// Up to two seconds per time stage and 100 percent sustain.
    #[must_use]
    pub fn with_stages(mut self, values: [u16; 4]) -> Self {
        self.data.0 = values.map(|v| v.min(2000));
        self.data.0[2] = values[2].min(100);
        self
    }
    fn value(&self, i: usize) -> String {
        format!("{}{}", self.data.0[i], if i == 2 { "%" } else { " ms" })
    }
    fn reading(&self) -> String {
        let i = if self.panel.small() { 0 } else { self.data.1 };
        format!("{} {}", STAGES[i], self.value(i))
    }
    fn arrange(&mut self, t: &Theme) {
        let values = std::array::from_fn::<_, 4, _>(|i| self.value(i));
        let f = &mut self.panel;
        for (i, name) in STAGES.iter().enumerate() {
            let r = if f.small() {
                f.area
            } else {
                column(f.area, i, 4, t.spacing.touch_gap)
            };
            f.value(
                i,
                r,
                name,
                [self.data.0[i] as i32, 0, if i == 2 { 100 } else { 2000 }],
                values[i].clone(),
            );
            if f.small() {
                break;
            }
        }
    }
    fn play(&mut self, a: Act) {
        let i = key(a);
        let r = self.panel.rect(i);
        self.data.1 = i;
        self.data.0[i] = amount(
            a,
            self.data.0[i] as i32,
            0,
            if i == 2 { 100 } else { 2000 },
            |p| {
                if i == 2 {
                    (0.71 - (p.y - r.y) / r.height) / 0.61
                } else {
                    (((p.x - r.x) / r.width - 0.15) / 0.7).clamp(0., 1.).powi(2)
                }
            },
        ) as u16;
    }
    fn draw(&self, c: &mut Canvas<'_>, t: &Theme) {
        let f = &self.panel;
        let p = &t.palette;
        let sustain = 0.71 - 0.61 * self.data.0[2] as f32 / 100.;
        let floor = if f.small() { 0.91 } else { 0.71 };
        let sustain = if f.small() {
            0.1 + (sustain - 0.1) * 0.81 / 0.61
        } else {
            sustain
        };
        let col = glance_color(t, 2);
        let points = std::array::from_fn::<_, 4, _>(|i| {
            let r = if f.small() {
                column(f.area, i, 4, 0.)
            } else {
                f.rect(i)
            };
            let x = if i == 2 {
                0.65
            } else {
                0.15 + 0.7 * (self.data.0[i] as f32 / 2000.).sqrt()
            };
            at(r, x, [0.1, sustain, sustain, floor][i])
        });
        let mut a = at(f.area, 0., floor);
        let mut curve = vec![a];
        for (i, &b) in points.iter().enumerate() {
            for j in 1..=12 {
                let x = j as f32 / 12.;
                let y = if i == 0 { x } else { 1. - (1. - x).powi(3) };
                curve.push(Point::new(a.x + (b.x - a.x) * x, a.y + (b.y - a.y) * y));
            }
            a = b;
        }
        c.draw_line(
            curve[0],
            at(f.area, 1., floor),
            t.border_width(),
            p.field_edge,
        );
        c.fill_polygon(&curve, col.with_alpha(0.09));
        for (w, alpha) in [
            (t.spacing.s4, 0.06),
            (t.spacing.s2, 0.16),
            (t.spacing.s0_5, 1.),
        ] {
            ribbon(c, &curve, w, 0., col.with_alpha(alpha));
        }
        for (i, name) in STAGES.iter().enumerate() {
            if f.small() && i > 0 {
                break;
            }
            let r = f.rect(i);
            let b = points[i];
            c.draw_line(
                b,
                Point::new(b.x, curve[0].y),
                t.border_width(),
                col.with_alpha(0.5),
            );
            c.fill_circle(b, t.spacing.s2, col);
            c.fill_circle(b, t.spacing.s1, p.surface);
            if !f.small() {
                let label = if f.large() { *name } else { &name[..1] };
                caption(
                    c,
                    section(r, 0., 0.8, 1., if f.large() { 0.08 } else { 0.2 }),
                    label,
                    t,
                    p.text,
                );
                if f.large() {
                    caption(c, section(r, 0., 0.88, 1., 0.1), &self.value(i), t, p.muted);
                }
            }
        }
    }
}
