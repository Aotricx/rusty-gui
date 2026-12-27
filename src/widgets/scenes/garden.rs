use super::*;
use std::f32::consts::TAU;

/// A week of growing plants for each habit. A flower means the goal was met.
pub type HabitGarden = ScenePanel<HabitWeek>;

/// Seven daily totals, oldest first, with a shared daily goal.
#[derive(Clone, Debug)]
pub struct HabitWeek {
    name: String,
    totals: [u32; 7],
    goal: u32,
}
impl HabitWeek {
    /// A goal of zero means any activity counts.
    pub fn new(name: impl Into<String>, totals: [u32; 7], goal: u32) -> Self {
        Self {
            name: name.into(),
            totals,
            goal: goal.max(1),
        }
    }
    /// Days meeting the goal.
    pub fn completed(&self) -> usize {
        self.totals.iter().filter(|&&v| v >= self.goal).count()
    }
    /// Consecutive days meeting the goal at the end of this week.
    pub fn streak(&self) -> usize {
        self.totals
            .iter()
            .rev()
            .take_while(|&&v| v >= self.goal)
            .count()
    }
    /// Original totals, in display order.
    pub fn totals(&self) -> &[u32; 7] {
        &self.totals
    }
}
impl ScenePage for HabitWeek {
    const NAME: &'static str = "habit";
    fn heading(&self) -> String {
        self.name.clone()
    }
    fn detail(&self) -> String {
        format!(
            "{} of 7 days  ·  Goal {}  ·  Streak {}",
            self.completed(),
            self.goal,
            self.streak()
        )
    }
    fn description(&self) -> String {
        format!(
            "{}, {}, daily totals {:?}",
            self.heading(),
            self.detail(),
            self.totals
        )
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let (p, s) = (&t.palette, t.spacing);
        let leaf = data_color(t, 5);
        let width = r.width / 7.;
        let size = (width * 0.16).min(s.s3);
        let ground = at(r, 0., 0.77).y;
        let soil = p.surface.mix(leaf, 0.13);
        c.fill_rounded_rect(
            r,
            CornerRadii::all(t.radii.xxl).inner(s.s4),
            p.surface.mix(leaf, 0.045),
        );
        for (i, &value) in self.totals.iter().enumerate() {
            let x = r.x + width * (i as f32 + 0.5);
            let progress = (value as f32 / self.goal as f32).min(1.);
            let height =
                (r.height * 0.53).min((ground - r.y - size * 2.4).max(0.)) * (0.2 + 0.8 * progress);
            let head = Point::new(x, ground - height);
            c.draw_line(
                Point::new(x - width * 0.31, ground),
                Point::new(x + width * 0.31, ground),
                s.s2,
                soil,
            );
            if value > 0 {
                c.draw_line(Point::new(x, ground), head, t.focus_width, leaf);
                for j in 0..(progress * 4.).ceil() as usize {
                    let side = if j % 2 == 0 { 1. } else { -1. };
                    let y = ground - height * (0.13 + 0.15 * j as f32);
                    let len = size * (1.65 - j as f32 * 0.16);
                    let mut blade = vec![];
                    for k in 0..=16 {
                        let a = TAU * k as f32 / 16.;
                        let d = (1. + a.cos()) * 0.5;
                        blade.push(Point::new(
                            x + side * len * d,
                            y - len * (0.65 * d + a.sin() * 0.21),
                        ));
                    }
                    c.fill_polygon(&blade, leaf.mix(data_color(t, 2), 0.18 * j as f32));
                }
                if value >= self.goal {
                    let petal = data_color(t, [4, 1, 6, 7, 4, 6, 1][i]);
                    for j in 0..6 {
                        let a = TAU * j as f32 / 6. + i as f32;
                        c.fill_circle(
                            Point::new(x + a.cos() * size, head.y + a.sin() * size),
                            size * 0.69,
                            petal,
                        );
                    }
                    c.fill_circle(head, size * 0.65, p.surface);
                    c.fill_circle(head, size * 0.41, data_color(t, 1));
                } else {
                    c.fill_circle(head, size * 0.5, leaf);
                }
            } else {
                c.fill_circle(Point::new(x, ground - s.s1), s.s1, p.muted);
            }
            line_label(
                c,
                Rect::new(
                    x - width * 0.5,
                    ground + s.s1,
                    width,
                    r.bottom() - ground - s.s1,
                ),
                &value.to_string(),
                t.type_scale.label,
                FontWeight::Medium,
                p.text,
                true,
            );
        }
    }
}
