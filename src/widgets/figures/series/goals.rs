use super::*;

struct Goal {
    actual: f64,
    goal: Option<f64>,
    max: f64,
}
impl SeriesChart {
    /// Compares nonnegative actuals to optional goals on one scale.
    /// Invalid actuals read as missing. An invalid goal is omitted.
    pub fn goals<N: Into<String>>(
        title: impl Into<String>,
        data: impl IntoIterator<Item = (N, f64, Option<f64>)>,
    ) -> Self {
        let valid = |x: &f64| x.is_finite() && *x >= 0.;
        let mut max = 0_f64;
        let data: Vec<_> = data
            .into_iter()
            .map(|(name, a, g)| {
                let goal = g.filter(valid);
                if valid(&a) {
                    max = max.max(a).max(goal.unwrap_or_default());
                }
                (name, a, goal)
            })
            .collect();
        if max == 0. {
            max = 1.;
        }
        let rows = data
            .into_iter()
            .map(|(name, actual, goal)| {
                Row::new(name, valid(&actual).then_some(Goal { actual, goal, max }))
            })
            .collect();
        let mut chart = Self::new(title, "Actual / goal   ·   Line marks goal", rows);
        chart.note_width = true;
        chart
    }
    /// Orders goals by descending shortfall. Ties retain their order and
    /// entries without goals come last. Other kinds of charts keep their order.
    #[must_use]
    pub fn most_behind_first(mut self) -> Self {
        let gap = |r: &Row| r.mark.as_ref().and_then(|m| m.gap()).unwrap_or(-1.);
        self.rows.sort_by(|a, b| gap(b).total_cmp(&gap(a)));
        self
    }
}
impl Mark for Goal {
    fn summary(&self, f: &Numbers) -> String {
        let a = f.value(self.actual);
        match self.goal {
            Some(g) => format!("{a} / {}", f.value(g)),
            None => a,
        }
    }
    fn gap(&self) -> Option<f64> {
        self.goal.map(|g| (g - self.actual).max(0.))
    }
    fn note(&self, f: &Numbers) -> String {
        match self.gap() {
            None => "No goal".into(),
            Some(0.) => "Goal reached".into(),
            Some(g) => format!("{} to go", f.value(g)),
        }
    }
    fn cells(&self, f: &Numbers) -> Vec<String> {
        vec![
            format!("Actual {}", f.value(self.actual)),
            self.goal
                .map_or_else(|| "No goal".into(), |v| format!("Goal {}", f.value(v))),
            self.note(f),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, p: Plot<'_>) {
        let t = p.t;
        let h = t.spacing.s2;
        p.bar(c, 0., 1., h, t.palette.border_subtle);
        p.bar(c, 0., (self.actual / self.max) as f32, h, p.ink);
        if let Some(goal) = self.goal {
            let x = (goal / self.max) as f32;
            let w = t.spacing.s1;
            c.fill_rect(
                Rect::new(p.x(x) - w / 2., p.r.y, w, p.r.height),
                t.palette.surface,
            );
            p.tick(c, x, t.palette.text);
        }
    }
}
