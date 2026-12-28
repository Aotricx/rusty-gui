//! Pool sets and a vocabulary flashcard.
use super::*;

/// A swim interval. Both split and stroke count refer to one length.
#[derive(Clone, Debug)]
pub struct SwimSet {
    /// Pool lane number.
    pub lane: u16,
    /// Stroke or drill name.
    pub stroke: String,
    /// Lengths completed in this interval.
    pub lengths: u16,
    /// Distance from wall to wall.
    pub pool_metres: u16,
    /// Average seconds for one length.
    pub split_seconds: u16,
    /// Average strokes for one length.
    pub strokes: u16,
}
impl SwimSet {
    fn distance(&self) -> u64 {
        u64::from(self.pool_metres) * u64::from(self.lengths)
    }
}
notebook!(
    SwimSession,
    SwimSet,
    "Inspect a swim session one set at a time."
);
impl Subject for SwimSet {
    fn page(&self, all: &[Self], _: usize, _: bool) -> Page {
        let total: u64 = all.iter().map(Self::distance).sum();
        Page {
            headline: format!("{} m", self.distance()),
            caption: format!("{} · Lane {}", self.stroke, self.lane),
            detail: format!(
                "{} × {} m · {} s · {} strokes · {total} m total",
                self.lengths, self.pool_metres, self.split_seconds, self.strokes
            ),
            action: "Next set",
            icon: IconName::ChevronRight,
        }
    }
    fn picture(
        &self,
        all: &[Self],
        index: usize,
        _: bool,
        f: &mut Field<'_, '_>,
        ink: Tones<'_>,
        size: GlanceSize,
    ) {
        let water = tone(ink, 0, 0.52);
        let surf = tone(ink, 2, 0.82);
        let white = ink.white();
        let deep = tone(ink, 0, 0.33);
        let buoy = tone(ink, 1, 0.77);
        f.rect([-71., 4., 142., 92.], 10., water);
        f.light((-15., 45.), [55., 40.], surf, 0.85);
        for j in 0..10 {
            for i in 0..6 {
                let x = -62. + i as f32 * 21. + (j % 3) as f32 * 3.;
                let y = 10. + j as f32 * 8.;
                f.line((x, y), (x + 9., y - 2.), 1.3, white.with_alpha(0.23));
            }
        }
        // Floating lane ropes, with flags near each wall.
        for y in [28., 72.] {
            f.line((-70., y + 2.), (70., y + 2.), 2., deep.with_alpha(0.55));
            for i in -15i32..=15 {
                let x = i as f32 * 4.5;
                let color = if i.abs() >= 11 {
                    buoy
                } else if i % 2 == 0 {
                    white
                } else {
                    deep
                };
                f.rect([x - 2., y - 2., 4., 4.], 1., color);
            }
        }
        // A swimmer and the wake behind the kick.
        for side in [-1., 1.] {
            for i in 0..4 {
                let x = -45. + i as f32 * 11.;
                f.line(
                    (x, 50. + side * (10. - i as f32)),
                    (x + 6., 50. + side * 7.),
                    1.3,
                    white,
                );
            }
        }
        let skin = tone(ink, 1, 0.81);
        f.fill(
            "M-19 44 Q-32 41 -43 46 L-54 45 Q-58 47 -54 49 L-21 49 Z",
            skin,
        );
        f.fill(
            "M-21 50 L-38 52 L-48 51 Q-53 54 -49 55 Q-33 59 -19 54 Z",
            skin,
        );
        f.fill("M-24 45 Q-5 39 10 41 L16 51 L5 58 L-25 54 Z", deep);
        f.fill("M-2 43 Q12 32 19 44 L18 55 Q14 65 -4 55 Z", skin);
        f.line((12., 42.), (31., 39.), 5., skin);
        f.line((31., 39.), (47., 42.), 4., skin);
        f.line((12., 57.), (2., 65.), 5., skin);
        f.line((2., 65.), (-14., 61.), 4., skin);
        f.dot(19., 50., 7., deep);
        f.dot(20., 49., 6., buoy);
        f.line((22., 44.), (22., 54.), 1.6, deep);
        if size == GlanceSize::Large {
            let max = all
                .iter()
                .map(Self::distance)
                .max()
                .unwrap_or_default()
                .max(1);
            let n = all.len();
            let pitch = 112. / n as f32;
            for (i, set) in all.iter().enumerate() {
                let x = -56. + (i as f32 + 0.5) * pitch;
                let w = pitch.min(12.) * 0.6;
                let h = 12. * set.distance() as f32 / max as f32;
                if h > 0. {
                    f.rect(
                        [x - w * 0.5, 92. - h, w, h],
                        1.,
                        if i == index { white } else { deep },
                    );
                }
                if i == index {
                    f.dot(x, 77., 1.5, white);
                }
            }
        }
    }
}

/// The prompt and answer for a day of study.
#[derive(Clone, Debug)]
pub struct StudyWord {
    /// Prompt on the front.
    pub word: String,
    /// Translation on the back.
    pub meaning: String,
    /// Usage example.
    pub example: String,
    /// Consecutive study days.
    pub streak: u32,
}
notebook!(
    DailyWord,
    StudyWord,
    "Turn over the word of the day to reveal its meaning."
);
impl Subject for StudyWord {
    const FLIP: bool = true;
    fn page(&self, _: &[Self], _: usize, back: bool) -> Page {
        Page {
            headline: if back { &self.meaning } else { &self.word }.clone(),
            caption: format!("{}-day streak", self.streak),
            detail: self.example.clone(),
            action: if back { "Show word" } else { "Show meaning" },
            icon: IconName::Book,
        }
    }
    fn picture(
        &self,
        _: &[Self],
        _: usize,
        back: bool,
        f: &mut Field<'_, '_>,
        ink: Tones<'_>,
        size: GlanceSize,
    ) {
        let cover = tone(ink, 6, 0.56);
        let ribbon = tone(ink, 7, 0.69);
        let paper = ink.white().mix(cover, if ink.dark { 0. } else { 0.08 });
        let edge = cover.mix(paper, 0.6);
        f.light((0., 46.), [70., 49.], cover, 0.23);
        // Splayed pages, with a ribbon moving from prompt to answer.
        for side in [-1., 1.] {
            let pt = |x: f32, y| (x * side, y);
            f.poly(
                &[pt(0., 26.), pt(65., 13.), pt(65., 78.), pt(0., 91.)],
                cover,
            );
            for layer in (0..=3).rev() {
                let dy = layer as f32 * 2.;
                let mut page = Vec::new();
                for i in 0..=20 {
                    let u = i as f32 / 20.;
                    page.push(pt(u * 59., 25. + dy - 32. * u + 21. * u * u));
                }
                for i in (0..=20).rev() {
                    let (x, y) = page[i];
                    page.push((x, y + 55.));
                }
                f.poly(
                    &page,
                    if layer == 0 {
                        paper
                    } else {
                        edge.mix(paper, 0.15 * layer as f32)
                    },
                );
            }
            for j in 0..5 {
                let y = 31. + j as f32 * 8.;
                f.line(pt(10., y), pt(28., y - 6.), 2., edge);
                f.line(
                    pt(28., y - 6.),
                    pt(if j == 4 { 36. } else { 50. }, y - 7.),
                    2.,
                    edge,
                );
            }
        }
        f.line((0., 26.), (0., 80.), 2., edge);
        let x = if back { -38. } else { 38. };
        f.poly(
            &[
                (x - 6., 12.),
                (x + 6., 12.),
                (x + 6., 46.),
                (x, 40.),
                (x - 6., 46.),
            ],
            ribbon,
        );
        if size == GlanceSize::Large {
            for i in 0..7 {
                let x = (i as f32 - 3.) * 9.;
                f.dot(
                    x,
                    96.,
                    2.5,
                    if i < self.streak.min(7) { cover } else { edge },
                );
            }
        }
    }
}
