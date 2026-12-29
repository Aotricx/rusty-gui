use super::*;
/// Gross mass and recipe supplied by a scale and its caller.
#[derive(Debug, Clone)]
pub struct ScaleReading {
    /// Current gross mass in grams.
    pub grams: f32,
    /// Ingredient names and target grams, in order.
    pub recipe: Vec<(String, f32)>,
    /// Zero-based index of the current ingredient.
    pub step: usize,
    tare: f32,
}
impl ScaleReading {
    /// A new reading at the indicated recipe step.
    pub fn new(grams: f32, recipe: Vec<(String, f32)>, step: usize) -> Self {
        Self {
            grams,
            recipe,
            step,
            tare: 0.,
        }
    }
    fn net(&self) -> f32 {
        self.grams - self.tare
    }
    fn ingredient(&self) -> Option<&(String, f32)> {
        self.recipe.get(self.step)
    }
}
report!(
    KitchenScale,
    ScaleReading,
    "A live scale with a local tare and ingredient target."
);
impl KitchenScale {
    /// The current mass with the tare removed.
    pub fn grams(&self) -> f32 {
        self.data.net()
    }
    /// Returns to the gross reading.
    pub fn clear_tare(&mut self) {
        self.data.tare = 0.;
    }
}
impl Feed for ScaleReading {
    const NAME: &'static str = "Kitchen scale";
    const FILLS: bool = false;
    fn action(&self) -> Option<&'static str> {
        self.grams.is_finite().then_some("Tare")
    }
    fn press(&mut self) {
        self.tare = self.grams;
    }
    fn replace(&mut self, mut data: Self) {
        data.tare = self.tare;
        *self = data;
    }
    fn targets(&self) -> [f32; 4] {
        let ratio = self.ingredient().map_or(0., |(_, g)| part(self.net() / g));
        [ratio, 0., 0., 0.]
    }
    fn reading(&self) -> Reading {
        let mut title = "Weight".to_string();
        let mut note = String::new();
        let mut step = "–".to_string();
        if let Some((name, target)) = self.ingredient() {
            title = name.clone();
            let delta = ((self.net() - target) * 100.).round() / 100.;
            note = if delta > 0. {
                format!("Too much · {delta} g")
            } else if delta == 0. {
                "Target reached".into()
            } else {
                format!("{} g left", -delta)
            };
            step = format!("{} of {}", self.step + 1, self.recipe.len());
        }
        let next = self
            .recipe
            .get(self.step.saturating_add(1))
            .map_or("–", |(name, _)| name);
        Reading {
            title,
            value: format!("{} g", (self.net() * 100.).round() / 100.),
            note,
            facts: [
                ("Step", step),
                ("Next", next.into()),
                (
                    "Target",
                    self.ingredient()
                        .map_or("–".into(), |(_, g)| format!("{g} g")),
                ),
            ],
        }
    }
    fn caption(&self, c: &mut Canvas<'_>, panel: Panel, a: &Reading) {
        let Panel { r, ink, size } = panel;
        let t = ink.t;
        let s = t.spacing;
        let f = t.type_scale;
        let p = &t.palette;
        let small = size == GlanceSize::Small;
        let align = if small { 0.5 } else { 0. };
        let h = if small { s.s4 } else { s.s6 };
        let title = if small {
            format!("{} · {}", a.title, a.facts[2].1)
        } else {
            a.title.clone()
        };
        let status = panel.note(&a.note);
        let color = if ink.state.is_live()
            && self
                .ingredient()
                .is_some_and(|(_, goal)| self.net() > *goal)
        {
            p.danger
        } else {
            p.text
        };
        if size == GlanceSize::Large {
            let left = col(r, 0., r.width - s.s8 * 3. - s.s2);
            line(
                c,
                t,
                row(r, 0., h),
                &format!("{}  ·  Step {}", a.title, a.facts[0].1),
                f.copy_lg,
                p.text,
                0.,
            );
            line(c, t, row(left, h + s.s1, h), status, f.heading, color, 0.);
            line(
                c,
                t,
                row(left, h * 2. + s.s2, h),
                &format!("Target {} · Next {}", a.facts[2].1, a.facts[1].1),
                f.label,
                p.muted,
                0.,
            );
        } else {
            line(
                c,
                t,
                row(r, 0., h),
                &title,
                if small { f.label } else { f.heading },
                p.text,
                align,
            );
            if !small {
                line(
                    c,
                    t,
                    row(r, h, h),
                    &format!("Target {}", a.facts[2].1),
                    f.copy,
                    p.muted,
                    0.,
                );
            }
            line(
                c,
                t,
                row(r, if small { h } else { h * 2. }, h),
                status,
                if small { f.label } else { f.copy },
                color,
                align,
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
        let t = ink.t;
        let s = t.spacing;
        let fill = ink.of(0, [0.48, 0.73], 0.16);
        let flour = ink.of(3, [0.89, 0.87], 0.06);
        let metal = ink.steel(0.55);
        let k = now[0];
        let base_h = if size == GlanceSize::Small {
            r.height
        } else {
            (r.height * 0.36).max(s.s8)
        };
        let width = if size == GlanceSize::Small {
            r.width - s.s2
        } else {
            (r.height * 1.13).min(r.width - s.s2)
        };
        let base = Rect::new(
            r.center().x - width * 0.5,
            r.bottom() - base_h,
            width,
            base_h,
        );
        let corner = CornerRadii::all(t.radii.md);
        c.fill_rounded_rect(base, corner, metal);
        let inset = s.s1;
        let screen = base.inset(Insets::all(inset));
        c.fill_rounded_rect(screen, corner.inner(inset), t.palette.surface);
        let h = screen.height - s.s2;
        let px = if h >= s.s8 + s.s5 {
            t.type_scale.display * 1.5
        } else if h >= s.s8 {
            t.type_scale.display
        } else if h >= s.s6 {
            t.type_scale.heading
        } else {
            t.type_scale.copy
        };
        line(
            c,
            t,
            row(screen, 0., h),
            &self.reading().value,
            px,
            t.palette.text,
            0.5,
        );
        if self.ingredient().is_some() {
            let track = Rect::new(
                screen.x + s.s2,
                screen.bottom() - s.s2,
                screen.width - s.s4,
                s.s1,
            );
            let radius = CornerRadii::all(s.s0_5);
            c.fill_rounded_rect(track, radius, t.palette.border);
            if k > 0. {
                c.fill_rounded_rect(col(track, 0., track.width * k), radius, fill);
            }
        }
        if size == GlanceSize::Small {
            return;
        }
        let mut f = field(c, row(r, 0., r.height - base_h), 140., 62.);
        f.o.y = base.y - f.scale * 62.;
        f.fill(
            "M-69 17 Q-60 52 -23 62 L23 62 Q60 52 69 17 Z",
            ink.steel(0.81),
        );
        f.fill("M-69 17 Q-60 52 -23 62 L23 62 Q-30 53 -47 17 Z", metal);
        f.fill(
            "M-69 17 Q-67 4 0 5 Q67 4 69 17 Q66 31 0 30 Q-66 31 -69 17 Z",
            ink.steel(0.19),
        );
        f.fill(
            "M12 31 Q41 30 61 25 Q51 47 21 57 Q35 45 36 32 Z",
            ink.white().with_alpha(0.18),
        );
        if k > 0. {
            f.stamp(
                "M-52 1 Q-30 -6 -4 -21 Q8 -26 52 1 Q24 9 -52 1 Z",
                (0., 23.),
                [0., k.sqrt()],
                flour,
            );
            f.stamp(
                "M-4 -21 Q8 -26 52 1 Q32 4 15 4 Q9 -14 -4 -21 Z",
                (0., 23.),
                [0., k.sqrt()],
                ink.of(3, [0.75, 0.71], 0.11).with_alpha(0.48),
            );
        }
        f.fill(
            "M-69 17 Q0 37 69 17 Q67 28 0 31 Q-64 29 -69 17 Z",
            ink.steel(0.99),
        );
    }
}
