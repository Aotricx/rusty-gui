use super::*;

/// Match scores for a fixture list or live results panel.
pub type Scoreboard = ScenePanel<MatchScore>;

/// One pair of teams and their score at the named stage of a match.
#[derive(Clone, Debug)]
pub struct MatchScore {
    pub(in crate::widgets) stage: String,
    pub(in crate::widgets) remaining: Option<std::time::Duration>,
    pub(in crate::widgets) sides: [(String, u32); 2],
    periods: Vec<(String, [u32; 2])>,
    badges: Option<[std::sync::Arc<crate::scene::ImageData>; 2]>,
}
impl MatchScore {
    /// Pass a period or final status and the names and points of the two sides.
    pub fn new(
        stage: impl Into<String>,
        home: impl Into<String>,
        a: u32,
        away: impl Into<String>,
        b: u32,
    ) -> Self {
        Self {
            stage: stage.into(),
            remaining: None,
            periods: Vec::new(),
            badges: None,
            sides: [(home.into(), a), (away.into(), b)],
        }
    }
    /// Sums period scores, in order, including any extra time. Scores are per period.
    pub fn from_periods(
        stage: impl Into<String>,
        home: impl Into<String>,
        away: impl Into<String>,
        periods: impl IntoIterator<Item = (impl Into<String>, u32, u32)>,
    ) -> Self {
        let mut game = Self::new(stage, home, 0, away, 0);
        for (period, h, a) in periods {
            game.periods.push((period.into(), [h, a]));
            game.sides[0].1 = game.sides[0].1.saturating_add(h);
            game.sides[1].1 = game.sides[1].1.saturating_add(a);
        }
        game
    }
    /// Home and away points in display order.
    pub fn totals(&self) -> [u32; 2] {
        [self.sides[0].1, self.sides[1].1]
    }
    /// Supplies team artwork, home first. Each badge keeps its aspect ratio.
    #[must_use]
    pub fn with_badges(
        mut self,
        home: std::sync::Arc<crate::scene::ImageData>,
        away: std::sync::Arc<crate::scene::ImageData>,
    ) -> Self {
        self.badges = Some([home, away]);
        self
    }
    fn columns(&self, width: f32, t: &Theme) -> usize {
        ((width / (t.type_scale.copy * 4.)) as usize)
            .max(1)
            .min(self.periods.len().max(1))
    }
    /// Shows the current period with the remaining time supplied by the score feed.
    /// Pass a new reading on a clock change. The clock never counts down by itself.
    #[must_use]
    pub fn with_time_left(mut self, time: std::time::Duration) -> Self {
        self.remaining = Some(time);
        self
    }
    /// Team ahead, absent on a tie.
    pub fn leader(&self) -> Option<&str> {
        match self.sides[0].1.cmp(&self.sides[1].1) {
            std::cmp::Ordering::Less => Some(&self.sides[1].0),
            std::cmp::Ordering::Greater => Some(&self.sides[0].0),
            std::cmp::Ordering::Equal => None,
        }
    }
}
impl ScenePage for MatchScore {
    const NAME: &'static str = "match";
    fn heading(&self) -> String {
        self.remaining.map_or_else(
            || self.stage.clone(),
            |time| {
                format!(
                    "{}  ·  {} left",
                    self.stage,
                    crate::widgets::voice::clock(time)
                )
            },
        )
    }
    fn detail(&self) -> String {
        match self.leader() {
            Some(name) => format!("{name} by {}", self.sides[0].1.abs_diff(self.sides[1].1)),
            None => "Tied".into(),
        }
    }
    fn description(&self) -> String {
        let [(home, a), (away, b)] = &self.sides;
        let mut out = format!(
            "{}, {home} {a}, {away} {b}, {}",
            self.heading(),
            self.detail()
        );
        for (name, [a, b]) in &self.periods {
            out.push_str(&format!(", {name} {a} to {b}"));
        }
        out
    }
    fn extra_height(&self, width: f32, t: &Theme) -> f32 {
        self.periods.len().div_ceil(self.columns(width, t)) as f32
            * ((t.type_scale.copy + t.spacing.s1) * 2. + t.spacing.s3)
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (p, s, a) = (&t.palette, t.spacing, t.type_scale);
        let cols = self.columns(r.width, t);
        let rows = self.periods.len().div_ceil(cols);
        let cell = r.width / cols as f32;
        let line = a.copy + s.s1;
        let stride = line * 2. + s.s3;
        let head = (r.height - stride * rows as f32).max(r.height.min(a.display * 4.));
        for (i, (name, [home, away])) in self.periods.iter().enumerate() {
            let x = r.x + cell * (i % cols) as f32;
            let y = r.y + head + s.s3 + stride * (i / cols) as f32;
            if y + 2. * line > r.bottom() + t.border_width() {
                break;
            }
            if i % cols != 0 {
                c.draw_line(
                    Point::new(x, y + s.s1),
                    Point::new(x, y + line * 2. - s.s1),
                    t.border_width(),
                    p.border_subtle,
                );
            }
            line_label(
                c,
                Rect::new(x, y, cell, line),
                name,
                a.label,
                FontWeight::Medium,
                p.muted,
                true,
            );
            line_label(
                c,
                Rect::new(x, y + line, cell, line),
                &format!("{home} – {away}"),
                a.copy,
                FontWeight::SemiBold,
                p.text,
                true,
            );
        }
        let r = Rect::new(r.x, r.y, r.width, head);
        let gap = s.s3;
        let width = (r.width - gap) * 0.5;
        for (i, (team, points)) in self.sides.iter().enumerate() {
            let rect = Rect::new(r.x + i as f32 * (width + gap), r.y, width, r.height);
            let color = data_color(t, i);
            let corners = CornerRadii::all(t.radii.xxl).inner(s.s4);
            let tint = p.surface.mix(color, 0.1);
            let bg = if p.text.contrast_ratio(tint) >= 4.5 {
                tint
            } else {
                p.surface
            };
            c.fill_rounded_rect(rect, corners, bg);
            let ink = p.text;
            let weight = match points.cmp(&self.sides[1 - i].1) {
                std::cmp::Ordering::Greater => FontWeight::Bold,
                std::cmp::Ordering::Less => FontWeight::Regular,
                std::cmp::Ordering::Equal => FontWeight::SemiBold,
            };
            let mark = at(rect, 0.5, 0.18);
            let size = s.s3;
            if let Some(images) = &self.badges {
                let image = &images[i];
                let scale = (size * 2.) / (image.width().max(image.height()) as f32);
                let (w, h) = (image.width() as f32 * scale, image.height() as f32 * scale);
                let area = Rect::new(mark.x - w * 0.5, mark.y - h * 0.5, w, h);
                c.draw_shared_image(image, area, area, CornerRadii::all(t.radii.xs), 1.);
            } else {
                let badge = |x: f32, y: f32| Point::new(mark.x + size * x, mark.y + size * y);
                c.fill_polygon(
                    &[
                        badge(-1., -0.85),
                        badge(1., -0.85),
                        badge(0.8, 0.42),
                        badge(0., 1.),
                        badge(-0.8, 0.42),
                    ],
                    color,
                );
                if i == 0 {
                    c.draw_line(
                        badge(-0.45, -0.4),
                        badge(0.35, 0.35),
                        t.focus_width,
                        p.surface,
                    );
                } else {
                    c.fill_circle(mark, s.s1, p.surface);
                }
            }
            line_label(
                c,
                Rect::new(
                    rect.x + s.s1,
                    rect.y + r.height * 0.25,
                    width - 2. * s.s1,
                    r.height * 0.19,
                ),
                team,
                // A name is written smaller before it is cut.
                (a.copy_lg
                    * ((width - s.s2)
                        / crate::font::measure_text(team, a.copy_lg, weight)
                            .width
                            .max(1.))
                    .min(1.))
                .max(a.label.min(a.copy_lg)),
                weight,
                ink,
                true,
            );
            let digits = points.to_string();
            let size = a.display * 2.;
            let measured = crate::font::measure_text(&digits, size, weight).width;
            let fit = size * ((width - s.s2) / measured).min(1.);
            line_label(
                c,
                Rect::new(rect.x, rect.y + r.height * 0.4, width, r.height * 0.53),
                &digits,
                fit.max(a.label),
                weight,
                ink,
                true,
            );
        }
    }
}
