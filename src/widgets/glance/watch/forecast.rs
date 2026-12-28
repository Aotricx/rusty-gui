//! Both forecasts have a time axis on the image, with local hours and playback.
use super::*;

#[derive(Default)]
struct Timeline {
    sky: Still,
    playing: bool,
    elapsed: f32,
    origin: Option<usize>,
    clouds: Vec<u8>,
}
const PLAY: usize = 1;
const CADENCE: f32 = 500.;
impl Timeline {
    fn pause(&mut self) {
        self.playing = false;
        self.elapsed = 0.;
    }
    fn step(&mut self, a: Act, index: &mut usize, count: usize) -> Option<usize> {
        if let Act::Press(PLAY) = a {
            self.playing = !self.playing;
            self.elapsed = 0.;
            return None;
        }
        self.pause();
        let last = count - 1;
        let to = match a {
            Act::Press(_) => (*index + 1) % count,
            Act::Step(_, by) => (*index as f64 + by) as usize,
            Act::End(_, end) => {
                if end {
                    last
                } else {
                    0
                }
            }
            Act::Set(_, v) => v.round() as usize,
            Act::Undo(_) => {
                if let Some(i) = self.origin.take() {
                    *index = i;
                }
                return None;
            }
            Act::Drop(_) => *index,
            Act::Drag(..) => return None,
        }
        .min(last);
        let old = self.origin.take().unwrap_or(*index);
        *index = to;
        (old != to).then_some(to)
    }
}
macro_rules! forecast {
    ($name:ident,$reading:ident,$doc:literal) => {
        face!($name, $reading, Timeline, $doc);
        impl Face for $name {
            fn summary(&self) -> String {
                self.report()
            }
            fn refresh(&mut self) {
                self.state.sky = Still::default();
                self.state.pause();
                self.state.origin = None;
            }
            fn settle(&mut self) {
                self.state.pause();
            }
            fn moving(&self) -> bool {
                self.state.playing
            }
            fn interval(&self) -> Option<f32> {
                Some(CADENCE - self.state.elapsed)
            }
            fn advance(&mut self, dt: f32) -> bool {
                self.state.elapsed += dt;
                if self.state.elapsed < CADENCE {
                    return false;
                }
                let steps = (self.state.elapsed / CADENCE) as usize;
                self.state.elapsed %= CADENCE;
                self.index = self.index.wrapping_add(steps) % self.readings.len();
                true
            }
            fn arrange(&mut self, ctx: &UiContext<'_>) {
                let r = self.area;
                let t = ctx.theme;
                self.picture = if self.small() {
                    top(r, r.height - t.spacing.s6)
                } else if self.large() {
                    top(r, r.height * 0.7)
                } else {
                    r
                };
                if self.readings.len() < 2 || self.small() {
                    self.state.pause();
                    if self.readings.len() > 1 {
                        self.controls
                            .add(0, self.picture, "Next forecast", Deed::Press, true);
                    }
                    return;
                }
                let band = bottom(self.picture, t.control_heights.touch);
                let play = self.duration > 0.;
                if play {
                    self.controls.add(
                        PLAY,
                        right(band, band.height),
                        if self.state.playing { "Pause" } else { "Play" },
                        Deed::Toggle(self.state.playing),
                        true,
                    );
                }
                let r = if play {
                    left(band, band.width - band.height - t.spacing.touch_gap)
                } else {
                    band
                };
                self.controls.add(
                    0,
                    r,
                    "Forecast time",
                    Deed::Turn(
                        [self.index as f64, 0., (self.readings.len() - 1) as f64, 1.],
                        self.report(),
                    ),
                    true,
                );
                self.controls.grip(r);
            }
            fn act(&mut self, a: Act) {
                if let Act::Drag(_, p) = a {
                    self.state.pause();
                    self.state.origin.get_or_insert(self.index);
                    self.index = (along(self.controls.rect(0), p.x)
                        * (self.readings.len() - 1) as f64)
                        .round() as usize;
                } else if let Some(to) = self.state.step(a, &mut self.index, self.readings.len()) {
                    self.change = Some(to);
                }
            }
            fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                let t = ctx.theme;
                let item = &self.readings[self.index];
                self.card.paint_picture(c, self.picture, None, t, |c, r| {
                    let h = if self.controls.has(0) && !self.small() {
                        t.control_heights.touch
                    } else {
                        0.
                    };
                    let scene = top(r, r.height - h);
                    let sky = if self.small() || self.large() {
                        scene
                    } else {
                        left(scene, scene.width * 0.55)
                    };
                    self.state
                        .sky
                        .paint(c, sky, t, &self.card, self.index, |c| {
                            item.draw(c, sky, t, &self.card)
                        });
                    if !self.large() && !self.small() {
                        let data = right(scene, scene.width - sky.width);
                        c.fill_rect(data, Tones::new(t, &self.card).night());
                        self.readout(c, data, t);
                    }
                    if h > 0. {
                        let band = bottom(r, h);
                        let ink = Tones::new(t, &self.card);
                        c.fill_rect(band, ink.night());
                        let strip = self.controls.rect(0);
                        let w = strip.width - strip.height;
                        let last = self.readings.len() - 1;
                        let at = |i: usize| {
                            Point::new(
                                strip.x + h * 0.5 + w * i as f32 / last as f32,
                                strip.y + t.spacing.s3,
                            )
                        };
                        c.draw_line(at(0), at(last), t.border_width(), ink.white());
                        let jump = (last as f32 / (w / h).floor().max(1.)).ceil() as usize;
                        for i in (0..last)
                            .step_by(jump)
                            .filter(|&i| i == 0 || last - i >= jump)
                            .chain([last])
                        {
                            let p = at(i);
                            c.fill_circle(p, t.spacing.s0_5, ink.white());
                            let label =
                                Rect::new(p.x - h * 0.5, strip.y + t.spacing.s5, h, t.spacing.s5);
                            text(
                                c,
                                t,
                                label,
                                &self.readings[i].time,
                                (t.type_scale.label, FontWeight::Medium),
                                ink.white(),
                                0.5,
                            );
                        }
                        c.fill_circle(at(self.index), t.spacing.s1_5, ink.white());
                        c.fill_circle(at(self.index), t.spacing.s0_5, ink.night());
                        if self.controls.has(PLAY) {
                            let button = self.controls.rect(PLAY).inset(Insets::all(t.spacing.s3));
                            draw_icon(
                                c,
                                button,
                                if self.state.playing {
                                    IconName::Pause
                                } else {
                                    IconName::Play
                                },
                                t.input_border_width(),
                                ink.white(),
                            );
                        }
                    }
                });
                if self.small() {
                    value(c, bottom(self.area, t.spacing.s6), &item.lines()[0], t, 0.5);
                }
                if self.large() {
                    self.details(
                        c,
                        bottom(
                            self.area,
                            self.area.height - self.picture.height - t.spacing.s1,
                        ),
                        t,
                    );
                }
            }
        }
    };
}
forecast!(
    AuroraCard,
    AuroraForecast,
    "Aurora visibility, cloud cover and solar wind by hour."
);
forecast!(
    WeatherRadar,
    RadarScan,
    "Radar echoes with time playback and a chart of rain at the observer."
);

fn on_night(c: &mut Canvas<'_>, r: Rect, lines: [String; 3], t: &Theme, card: &GlanceCard) {
    let ink = Tones::new(t, card);
    for (i, line) in lines.iter().enumerate() {
        let size = if i == 0 {
            t.type_scale.copy_lg
        } else {
            t.type_scale.label
        };
        text(
            c,
            t,
            row(r, i, 3, 0.),
            line,
            (size, FontWeight::SemiBold),
            ink.white(),
            0.5,
        );
    }
}
impl AuroraCard {
    /// Cloud cover percentages in forecast order. Omit missing hours at the end.
    #[must_use]
    pub fn with_clouds(mut self, clouds: impl IntoIterator<Item = u8>) -> Self {
        self.set_clouds(clouds);
        self
    }
    /// Update cloud cover alongside the hourly feed.
    pub fn set_clouds(&mut self, clouds: impl IntoIterator<Item = u8>) {
        self.state.clouds = clouds.into_iter().collect();
    }
    fn cover(&self, i: usize) -> String {
        self.state
            .clouds
            .get(i)
            .map_or_else(|| "—".to_string(), |v| format!("{}% cloud", (*v).min(100)))
    }
    fn report(&self) -> String {
        format!(
            "{}, {}",
            self.readings[self.index].lines().join(", "),
            self.cover(self.index)
        )
    }
    fn readout(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let [chance, kp, _] = self.readings[self.index].lines();
        on_night(c, r, [chance, kp, self.cover(self.index)], t, &self.card);
    }
    fn details(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let s = t.spacing;
        let item = &self.readings[self.index];
        let line = top(r, s.s6);
        value(
            c,
            left(line, r.width * 0.55),
            &format!(
                "Kp {:.1}  ·  {} km/s",
                item.kp_tenths as f32 / 10.,
                item.wind
            ),
            t,
            0.,
        );
        note(c, right(line, r.width * 0.45), "Visibility", t, 1.);
        let n = self.readings.len().min(3);
        let start = self.index.min(self.readings.len() - n);
        for i in start..start + n {
            let block = column(bottom(r, r.height - s.s6 - s.s1), i - start, n, s.s2);
            tile(c, block, i == self.index, t);
            let item = &self.readings[i];
            note(c, top(block, s.s5), &item.time, t, 0.5);
            title(c, block, &format!("{}%", item.chance.min(100)), t, 0.5);
            note(c, bottom(block, s.s5), &self.cover(i), t, 0.5);
        }
    }
}
impl WeatherRadar {
    fn report(&self) -> String {
        let item = &self.readings[self.index];
        format!("{}, here {} mm/h", item.lines().join(", "), item.here())
    }
    fn readout(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let item = &self.readings[self.index];
        on_night(
            c,
            r,
            [
                item.time.clone(),
                format!("Here {} mm/h", item.here()),
                item.lines()[1].clone(),
            ],
            t,
            &self.card,
        );
    }
    fn details(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let item = &self.readings[self.index];
        let s = t.spacing;
        let line = top(r, s.s8);
        title(
            c,
            left(line, line.width * 0.48),
            &format!("{} mm/h", item.here()),
            t,
            0.,
        );
        note(c, right(line, line.width * 0.5), &item.lines()[1], t, 1.);
        let chart = bottom(r, r.height - s.s8);
        let max = self
            .readings
            .iter()
            .map(RadarScan::here)
            .max()
            .unwrap_or(1)
            .max(1);
        let ink = Tones::new(t, &self.card);
        for (i, item) in self.readings.iter().enumerate() {
            let col = column(
                chart,
                i,
                self.readings.len(),
                s.s1.min(r.width / self.readings.len() as f32 * 0.2),
            );
            let h = (col.height - s.s5) * item.here() as f32 / max as f32;
            let bar = bottom(top(col, col.height - s.s5), h.max(s.s0_5));
            c.fill_rounded_rect(
                bar,
                CornerRadii::all(t.radii.sm),
                if i == self.index {
                    t.palette.accent
                } else {
                    tone(ink, 0, if ink.dark { 0.75 } else { 0.48 })
                },
            );
            if col.width >= s.s8 {
                note(c, bottom(col, s.s5), &item.time, t, 0.5);
            }
        }
    }
}
impl RadarScan {
    fn here(&self) -> u16 {
        self.cells
            .iter()
            .filter(|v| (v.east as f32).hypot(v.north as f32) <= v.radius as f32)
            .map(|v| v.rate)
            .max()
            .unwrap_or_default()
    }
}
