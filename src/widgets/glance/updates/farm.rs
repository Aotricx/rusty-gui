use super::*;
#[derive(Debug)]
struct Bank {
    jobs: Vec<PrintJob>,
    previous: Vec<f32>,
    phase: f32,
}
impl From<Vec<PrintJob>> for Bank {
    fn from(jobs: Vec<PrintJob>) -> Self {
        Self {
            jobs,
            phase: 0.,
            previous: Vec::new(),
        }
    }
}
report!(
    PrinterFarm,
    Bank,
    Vec<PrintJob>,
    "A bank of printers using the same jobs and filament profiles as PrintJob."
);
impl Feed for Bank {
    const NAME: &'static str = "Printer farm";
    const FILLS: bool = false;
    fn replace(&mut self, mut data: Self) {
        data.previous = data
            .jobs
            .iter()
            .enumerate()
            .map(|(i, j)| {
                self.jobs
                    .get(i)
                    .filter(|old| old.machine() == j.machine())
                    .map_or_else(|| j.part(), PrintJob::part)
            })
            .collect();
        let changed = data
            .previous
            .iter()
            .zip(&data.jobs)
            .any(|(prev, j)| *prev != j.part());
        data.phase = if changed { 1. - self.phase } else { self.phase };
        *self = data;
    }
    fn targets(&self) -> [f32; 4] {
        [self.phase, 0., 0., 0.]
    }
    fn details(&self) -> String {
        self.jobs
            .iter()
            .map(PrintJob::summary)
            .collect::<Vec<_>>()
            .join(", ")
    }
    fn reading(&self) -> Reading {
        let printing = self
            .jobs
            .iter()
            .filter(|j| j.stage() == &PrintStage::Printing)
            .count();
        let faults = self
            .jobs
            .iter()
            .filter(|j| matches!(j.stage(), PrintStage::Fault(_)))
            .count();
        let note = self
            .jobs
            .iter()
            .find(|j| matches!(j.stage(), PrintStage::Fault(_)))
            .map_or_else(
                || {
                    format!(
                        "{} ready",
                        self.jobs
                            .iter()
                            .filter(|j| j.stage() == &PrintStage::Done)
                            .count()
                    )
                },
                |j| format!("{} · {}", j.machine(), j.eta_or_status()),
            );
        let name = match self.jobs.len() {
            0 => "No printers".into(),
            1 => "1 printer".into(),
            n => format!("{n} printers"),
        };
        Reading {
            title: if faults == 0 {
                name
            } else {
                format!("{faults} stalled")
            },
            value: format!("{printing} printing"),
            note,
            facts: std::array::from_fn(|_| ("", String::new())),
        }
    }
    fn footer(&self, t: &Theme) -> f32 {
        t.spacing.s8 + t.spacing.s5
    }
    fn caption(&self, c: &mut Canvas<'_>, panel: Panel, a: &Reading) {
        let Panel { ink, r, size } = panel;
        let t = ink.t;
        let p = &t.palette;
        let f = t.type_scale;
        if size == GlanceSize::Large {
            let w = r.width * 0.5;
            line(
                c,
                t,
                row(col(r, 0., w), 0., r.height * 0.5),
                &a.value,
                f.heading,
                p.text,
                0.,
            );
            line(
                c,
                t,
                row(col(r, w, w), 0., r.height * 0.5),
                &a.title,
                f.copy,
                p.muted,
                1.,
            );
            line(
                c,
                t,
                row(r, r.height * 0.5, r.height * 0.5),
                panel.note(&a.note),
                f.copy,
                p.text,
                0.,
            );
        } else {
            panel.block(c, a);
            if size == GlanceSize::Medium {
                if let Some(job) = self
                    .jobs
                    .iter()
                    .filter(|j| j.stage() == &PrintStage::Printing)
                    .max_by(|a, b| a.part().total_cmp(&b.part()))
                {
                    line(
                        c,
                        t,
                        row(r, r.height - t.spacing.s5 * 2., t.spacing.s5),
                        job.machine(),
                        f.label,
                        p.muted,
                        0.,
                    );
                    line(
                        c,
                        t,
                        row(r, r.height - t.spacing.s5, t.spacing.s5),
                        &format!("{} · {:.0}%", job.eta_or_status(), job.part() * 100.),
                        f.copy,
                        p.text,
                        0.,
                    );
                }
            }
        }
    }
    fn picture(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        ink: Tones<'_>,
        now: [f32; 4],
        size: GlanceSize,
    ) {
        let jobs = &self.jobs;
        if jobs.is_empty() {
            return;
        }
        let t = ink.t;
        let s = t.spacing;
        let large = size == GlanceSize::Large;
        let cols = if jobs.len() <= 6 {
            jobs.len().min(3)
        } else {
            (jobs.len() as f32).sqrt().ceil() as usize
        };
        let rows = jobs.len().div_ceil(cols);
        let w = r.width / cols as f32;
        let h = r.height / rows as f32;
        for (i, job) in jobs.iter().enumerate() {
            let cell = Rect::new(
                r.x + (i % cols) as f32 * w,
                r.y + (i / cols) as f32 * h,
                w,
                h,
            );
            let fault = matches!(job.stage(), PrintStage::Fault(_));
            let done = job.part()
                + self
                    .previous
                    .get(i)
                    .map_or(0., |prev| (prev - job.part()) * (now[0] - self.phase).abs());
            let caption = large && h >= s.s8 * 2.;
            let gap = if rows > 1 { s.s1 } else { 0. };
            let line_h = if h < 110. {
                t.type_scale.label + 2.
            } else {
                s.s5
            };
            let text_h = if caption { line_h * 3. + gap } else { 0. };
            let height = (h - text_h).min(w * 1.34);
            let body = row(cell, (h - height - text_h) * 0.5, height);
            if caption {
                let text = Rect::new(cell.x, body.bottom(), cell.width, text_h);
                for (n, word) in [
                    job.machine(),
                    &job.eta_or_status(),
                    &format!("{:.0}%", job.part() * 100.),
                ]
                .iter()
                .enumerate()
                {
                    let color = if n == 1 && fault {
                        t.palette.danger
                    } else if n == 0 {
                        t.palette.text
                    } else {
                        t.palette.muted
                    };
                    line(
                        c,
                        t,
                        row(text, n as f32 * line_h, line_h),
                        word,
                        if n == 0 && line_h >= s.s5 {
                            t.type_scale.copy_lg
                        } else {
                            t.type_scale.label
                        },
                        color,
                        0.5,
                    );
                }
            }
            let mut f = field(c, body, 94., 126.);
            let color = job.tone(&ink);
            let steel = ink.steel(0.43);
            let lamp = if fault { ink.t.palette.danger } else { color };
            f.rect([-44., 4., 88., 118.], 6., steel);
            f.rect([-40., 18., 80., 92.], 3., ink.night());
            f.light((0., 85.), [38., 29.], color, 0.42);
            for x in [-35., 35.] {
                f.rect([x - 1., 20., 2., 85.], 0., ink.steel(0.72));
            }
            f.rect([-32., 98., 64., 5.], 1., ink.steel(0.84));
            f.rect([-34., 9., 18., 4.], 1., lamp);
            if fault {
                f.dot(27., 12., 11., lamp);
                f.line((27., 6.), (27., 13.), 2., ink.white());
                f.dot(27., 17., 1.3, ink.white());
            }
            let (wide, high, _) = job.profile().size();
            for layer in 0..20 {
                let k = layer as f32 / 20.;
                let width = wide * job.profile().wide(k);
                let y = 98. - (k + 0.05) * high;
                let paint = if k < done {
                    color
                } else {
                    color.with_alpha(0.16)
                };
                f.rect([-width, y, width * 2., high / 20. - 0.25], 0.5, paint);
                if k < done {
                    f.rect(
                        [-width * 0.64, y, width * 0.32, high / 20.],
                        0.5,
                        ink.white().with_alpha(0.33),
                    );
                }
            }
            let y = 98. - done * high;
            let x = if fault {
                24.
            } else {
                (done * 26.).sin() * wide * 0.6
            };
            f.rect([-36., y - 17., 72., 4.], 1., steel);
            f.rect([x - 9., y - 22., 18., 16.], 2., ink.steel(0.77));
            f.poly(&[(x - 5., y - 6.), (x + 5., y - 6.), (x, y)], lamp);
        }
    }
}
