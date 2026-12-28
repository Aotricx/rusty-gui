use super::*;
report!(
    PrinterFarm,
    Vec<PrintJob>,
    "A bank of printers using the same jobs and filament profiles as PrintJob."
);
impl Feed for Vec<PrintJob> {
    const NAME: &'static str = "Printer farm";
    fn targets(&self) -> [f32; 4] {
        std::array::from_fn(|i| self.get(i).map_or(0., PrintJob::part))
    }
    fn details(&self) -> String {
        self.iter()
            .map(PrintJob::summary)
            .collect::<Vec<_>>()
            .join(", ")
    }
    fn reading(&self) -> Reading {
        let printing = self
            .iter()
            .filter(|j| j.stage() == &PrintStage::Printing)
            .count();
        let faults = self
            .iter()
            .filter(|j| matches!(j.stage(), PrintStage::Fault(_)))
            .count();
        let note = self
            .iter()
            .find(|j| matches!(j.stage(), PrintStage::Fault(_)))
            .map_or_else(
                || format!("{} printers", self.len()),
                |j| format!("{} · {}", j.machine(), j.value()),
            );
        Reading {
            title: if faults > 0 {
                if faults == 1 {
                    "1 needs help".into()
                } else {
                    format!("{faults} need help")
                }
            } else {
                "Printer farm".into()
            },
            value: format!("{printing} printing"),
            note,
            facts: std::array::from_fn(|i| {
                self.get(i).map_or(("", String::new()), |j| {
                    (["Left", "Centre", "Right"][i], j.value())
                })
            }),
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
        if self.is_empty() {
            return;
        }
        let cols = self.len().min(3);
        let rows = self.len().div_ceil(cols);
        let w = r.width / cols as f32;
        let h = r.height / rows as f32;
        for (i, job) in self.iter().enumerate() {
            let mut cell = Rect::new(
                r.x + (i % cols) as f32 * w,
                r.y + (i / cols) as f32 * h,
                w,
                h,
            );
            let fault = matches!(job.stage(), PrintStage::Fault(_));
            if size == GlanceSize::Large && h > ink.t.spacing.s8 * 3. {
                cell.height -= ink.t.spacing.s6;
                let name = Rect::new(cell.x, cell.bottom(), w, ink.t.spacing.s6);
                text(
                    c,
                    ink.t,
                    name,
                    job.machine(),
                    (ink.t.type_scale.label, FontWeight::Medium),
                    ink.t.palette.text,
                    0.5,
                );
            }
            let done = now.get(i).copied().unwrap_or_else(|| job.part());
            let mut f = field(c, cell, 94., 126.);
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
