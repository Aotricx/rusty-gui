use super::*;
/// How far a shipment has come.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParcelStage {
    /// En route.
    Transit,
    /// The time is a revised estimate.
    Delayed,
    /// At the destination.
    Delivered,
}
/// Latest carrier report.
#[derive(Debug, Clone)]
pub struct ParcelScan {
    /// In travel order.
    pub stops: Vec<String>,
    /// Zero-based stop index plus fraction of the next leg.
    pub position: f32,
    /// Local arrival or delivery time.
    pub time: String,
    /// Carrier status.
    pub stage: ParcelStage,
}
report!(
    ParcelRoute,
    ParcelScan,
    "A parcel on a schematic route through its stops."
);
impl Feed for ParcelScan {
    const NAME: &'static str = "Parcel";
    fn targets(&self) -> [f32; 4] {
        let legs = self.stops.len().saturating_sub(1);
        let k = if self.stage == ParcelStage::Delivered {
            1.
        } else if legs == 0 {
            0.
        } else {
            part(self.position / legs as f32)
        };
        [k, 0., 0., 0.]
    }
    fn reading(&self) -> Reading {
        let state = match self.stage {
            ParcelStage::Transit => "Arriving",
            ParcelStage::Delivered => "Delivered",
            ParcelStage::Delayed => "Delayed",
        };
        let i = if self.stage == ParcelStage::Delivered {
            self.stops.len().saturating_sub(1)
        } else {
            (self.position as usize).min(self.stops.len().saturating_sub(1))
        };
        let at = |n| self.stops.get(n).cloned().unwrap_or_else(|| "–".into());
        Reading {
            title: state.into(),
            value: self.time.clone(),
            note: match self.stops.len().saturating_sub(i + 1) {
                0 => at(i),
                1 => "1 stop away".into(),
                n => format!("{n} stops away"),
            },

            facts: [
                if self.stage == ParcelStage::Delivered {
                    ("From", at(0))
                } else {
                    ("Last", at(i))
                },
                if i + 1 < self.stops.len() {
                    ("Next", at(i + 1))
                } else {
                    ("Via", at(i.saturating_sub(1)))
                },
                ("To", at(self.stops.len().saturating_sub(1))),
            ],
        }
    }
    fn caption(&self, c: &mut Canvas<'_>, panel: Panel, a: &Reading) {
        if panel.size != GlanceSize::Large {
            return panel.standard(c, a);
        }
        let Panel { r, ink, .. } = panel;
        let t = ink.t;
        let s = t.spacing;
        let p = &t.palette;
        let width = r.width * 0.48;
        Panel {
            r: col(r, 0., width),
            ..panel
        }
        .block(c, a);
        let x = r.x + width + s.s2;
        c.draw_line(
            Point::new(x, r.y + s.s2),
            Point::new(x, r.y + r.height * 0.5 + s.s2),
            t.input_border_width(),
            p.border,
        );
        for (i, (key, value)) in a.facts[..2].iter().enumerate() {
            let y = r.y + r.height * 0.5 * i as f32;
            c.fill_circle(
                Point::new(x, y + s.s2),
                s.s1,
                if i == 0 {
                    ink.of(0, [0.5, 0.74], 0.16)
                } else {
                    p.muted
                },
            );
            let block = Rect::new(x + s.s3, y, r.right() - x - s.s3, r.height * 0.5);
            line(
                c,
                t,
                row(block, 0., s.s4),
                key,
                t.type_scale.label,
                p.muted,
                0.,
            );
            line(
                c,
                t,
                row(block, s.s4, s.s5),
                value,
                t.type_scale.copy_lg,
                p.text,
                0.,
            );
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
        let mut f = Field::new(c, r, 100.);
        let w = r.width / f.scale;
        let road = ink.t.palette.surface;
        let park = ink.of(2, [0.86, 0.33], 0.065);
        f.rect([-w / 2., 0., w, 100.], 0., ink.of(0, [0.93, 0.26], 0.015));
        f.fill(
            "M-120 0 L-20 0 L-39 35 L-120 52 Z M24 100 L40 70 L120 57 L120 100 Z",
            park,
        );
        f.fill(
            "M-28 110 Q-39 64 2 39 Q19 28 8 -5 L24 -5 Q32 30 10 48 Q-23 74 -10 110 Z",
            ink.of(0, [0.79, 0.41], 0.08),
        );
        for i in -5..=5 {
            let d = i as f32 * 23.;
            f.line((d - 20., 100.), (d + 22., 0.), 2., road);
            f.line((-110., d + 23.), (110., d - 18.), 2., road);
        }
        if self.stops.is_empty() {
            return;
        }
        let color = ink.of(
            if self.stage == ParcelStage::Delayed {
                3
            } else {
                0
            },
            [0.5, 0.74],
            0.19,
        );
        let at = |k: f32| {
            (
                (k - 0.5) * (w - 30.),
                68. - 16. * k - 13. * (k * std::f32::consts::TAU).sin(),
            )
        };
        let path = |end: f32| {
            (0..=32)
                .map(|i| at(i as f32 / 32. * end))
                .collect::<Vec<_>>()
        };
        if self.stops.len() > 1 {
            f.ribbon(&path(1.), [8.; 2], road);
            f.ribbon(&path(1.), [4.; 2], ink.t.palette.muted);
            f.ribbon(&path(now[0]), [5.; 2], color);
        }
        let legs = self.stops.len().saturating_sub(1);
        for i in (0..=legs).step_by((legs as f32 * 10. / w).ceil().max(1.) as usize) {
            let k = i as f32 / legs.max(1) as f32;
            let (x, y) = at(k);
            f.dot(
                x,
                y,
                5.,
                if k <= now[0] {
                    color
                } else {
                    ink.t.palette.muted
                },
            );
            f.dot(x, y, 2.5, road);
        }
        let (x, y) = at(now[0]);
        f.light((x, y), [29., 29.], color, 0.38);
        f.dot(x, y, 6., road);
        f.dot(x, y, 4., color);
        f.line((x, y - 6.), (x, y - 17.), 1.6, ink.t.palette.text);
        let y = y - 34.;
        let gold = ink.of(3, [0.77, 0.81], 0.14);
        f.poly(
            &[(x - 12., y), (x, y - 6.), (x + 12., y), (x, y + 6.)],
            gold,
        );
        for sign in [-1., 1.] {
            let edge = x + 12. * sign;
            f.poly(
                &[(x, y + 6.), (edge, y), (edge, y + 12.), (x, y + 18.)],
                gold.mix(ink.night(), if sign < 0. { 0.14 } else { 0.4 }),
            );
        }
        f.line((x - 6., y - 3.), (x + 6., y + 3.), 3., ink.white());
        f.line((x + 6., y + 3.), (x + 6., y + 8.), 3., ink.white());
        if size == GlanceSize::Large && legs > 0 {
            let t = ink.t;
            let s = t.spacing;
            let next = (self.position as usize).saturating_add(1).min(legs);
            let first = if self.stage == ParcelStage::Delivered || next == legs {
                0
            } else {
                next
            };
            let width = r.width * 0.34;
            for (i, stop) in [first, legs].into_iter().enumerate() {
                let (u, v) = at(stop as f32 / legs as f32);
                let center = f.at(u, v);
                let x = if i == 1 {
                    r.right() - width - s.s2
                } else {
                    (center.x - width * 0.5).clamp(r.x + s.s2, r.right() - 2. * width - s.s4)
                };
                let tag = Rect::new(x, r.bottom() - s.s8, width, s.s6);
                f.c.draw_line(
                    Point::new(center.x, center.y + 5. * f.scale),
                    Point::new(tag.center().x, tag.y),
                    t.border_width(),
                    t.palette.muted,
                );
                label(f.c, t, tag, &self.stops[stop]);
            }
        }
    }
}
