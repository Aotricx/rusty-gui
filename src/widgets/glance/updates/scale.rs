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
    fn action(&self) -> Option<&'static str> {
        self.grams.is_finite().then_some("Tare")
    }
    fn short_note(&self) -> Option<String> {
        self.ingredient()
            .map(|(name, target)| format!("{name} · {target} g"))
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
            note = format!("Target {target} g");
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
                ("Tare", format!("{} g", self.tare)),
            ],
        }
    }
    fn picture(&self, c: &mut Canvas<'_>, r: Rect, ink: Tones<'_>, now: [f32; 4], _: GlanceSize) {
        let mut f = field(c, r, 154., 100.);
        let fill = ink.of(0, [0.48, 0.73], 0.16);
        let flour = ink.of(3, [0.89, 0.87], 0.06);
        let metal = ink.steel(0.55);
        let k = now[0];
        f.light((0., 89.), [79., 10.], ink.night(), 0.39);
        f.rect([-60., 64., 120., 25.], 6., ink.steel(0.25));
        f.rect([-60., 62., 120., 18.], 6., metal);
        f.rect([-46., 68., 92., 7.], 3., ink.night());
        if k > 0. {
            f.rect([-45., 69., 90. * k, 5.], 2., fill);
        }
        for i in 0..=30 {
            let x = (i - 15) as f32 * 4.5;
            let h = if i % 5 == 0 { 6. } else { 3. };
            f.line((x, 96.), (x, 96. + h), 1., ink.t.palette.muted);
        }
        let x = (k - 0.5) * 135.;
        f.poly(&[(x - 4., 90.), (x + 4., 90.), (x, 96.)], fill);
        f.fill(
            "M-69 17 Q-60 52 -23 62 L23 62 Q60 52 69 17 Z",
            ink.steel(0.81),
        );
        f.fill("M-69 17 Q-60 52 -23 62 L23 62 Q-30 53 -47 17 Z", metal);
        f.fill(
            "M-69 17 Q-67 4 0 5 Q67 4 69 17 Q66 31 0 30 Q-66 31 -69 17 Z",
            ink.steel(0.19),
        );
        if k > 0. {
            f.stamp(
                "M-52 1 Q-30 -6 -4 -21 Q8 -26 52 1 Q24 9 -52 1 Z",
                (0., 23.),
                [0., k.sqrt()],
                flour,
            );
        }
        f.fill(
            "M-69 17 Q0 37 69 17 Q67 28 0 31 Q-64 29 -69 17 Z",
            ink.steel(0.99),
        );
    }
}
