//! The reactions: ten small vector marks in the same hand as the characters.
use super::ink::{
    Digest, Inks, Pen, blob, bow, faded_picture, heart, leaf, lerp, mirrored, oval, polyline, pt,
    slab, star,
};
use crate::{
    Canvas, Rect, Theme, UiContext, data_color,
    graphics::{Frame, GeometryCache, PathBuilder, Transform2D},
};
use std::f32::consts::{PI, TAU};

/// A mark somebody puts on a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Reaction {
    /// A heart.
    Love,
    /// A raised thumb.
    Agree,
    /// Laughing with tears.
    Laugh,
    /// Wide-eyed.
    Wow,
    /// A tear.
    Sad,
    /// A party popper.
    Cheer,
    /// A pair of eyes: "I am looking at it".
    Looking,
    /// A light bulb.
    Idea,
    /// A flower: "thank you".
    Thanks,
    /// A rosette with a check mark.
    Done,
}
impl Reaction {
    /// Every reaction.
    pub const ALL: [Self; 10] = [
        Self::Love,
        Self::Agree,
        Self::Laugh,
        Self::Wow,
        Self::Sad,
        Self::Cheer,
        Self::Looking,
        Self::Idea,
        Self::Thanks,
        Self::Done,
    ];
    /// The six a compact bar shows by default.
    pub const COMMON: [Self; 6] = [
        Self::Agree,
        Self::Love,
        Self::Laugh,
        Self::Wow,
        Self::Looking,
        Self::Done,
    ];
    /// Short name, shown beside the mark and read out.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Love => "Love it",
            Self::Agree => "Agree",
            Self::Laugh => "Funny",
            Self::Wow => "Wow",
            Self::Sad => "Oh no",
            Self::Cheer => "Hooray",
            Self::Looking => "Looking",
            Self::Idea => "Good idea",
            Self::Thanks => "Thank you",
            Self::Done => "Done",
        }
    }
    /// Data hues of the mark and its second color.
    const fn hues(self) -> (usize, usize) {
        match self {
            Self::Love => (7, 4),
            Self::Agree => (3, 0),
            Self::Laugh => (3, 0),
            Self::Wow => (0, 3),
            Self::Sad => (6, 0),
            Self::Cheer => (4, 3),
            Self::Looking => (2, 0),
            Self::Idea => (3, 0),
            Self::Thanks => (4, 5),
            Self::Done => (5, 3),
        }
    }
    pub(crate) fn inks(self, t: &Theme) -> Inks {
        let (a, b) = self.hues();
        Inks::new(t, a, b)
    }
}

/// Head shape shared by the faces: a pebble rather than a ball.
pub(crate) fn head(pen: &mut Pen<'_>, i: &Inks) {
    let shape = mirrored(&[
        (0., -40.),
        (25., -35.),
        (40., -10.),
        (37., 17.),
        (21., 35.),
        (0., 39.),
    ]);
    pen.shape(&shape, i.shade, i.line);
    pen.with(
        Transform2D::scale(0.92, 0.92).then(Transform2D::translate(-1.8, -2.4)),
        |pen| pen.fill(&shape, i.body),
    );
}

/// Draws `kind` around the origin, about 88 units wide. `act` runs through its small gesture;
/// `0` and `1` are the resting picture.
pub(crate) fn draw(pen: &mut Pen<'_>, kind: Reaction, i: &Inks, act: f32) {
    let act = act.clamp(0., 1.);
    // Out and back, without passing the resting place.
    let swing = (act * PI).sin();
    match kind {
        Reaction::Love => {
            let k = 1. - 0.12 * swing;
            pen.with(Transform2D::scale(k, k), |pen| {
                let shape = heart(pt(0., 1.), 82.);
                pen.shape(&shape, i.shade, i.line);
                pen.with(
                    Transform2D::scale(0.88, 0.88).then(Transform2D::translate(-2., -2.6)),
                    |pen| pen.fill(&shape, i.body),
                );
                pen.with(
                    Transform2D::rotate(-0.6).then(Transform2D::translate(-20., -16.)),
                    |pen| pen.fill(&oval(0., 0., 9., 5.4), i.light),
                );
            });
        }
        Reaction::Agree => {
            pen.with(
                Transform2D::rotate_about(-0.2 * swing, pt(-30., 30.))
                    .then(Transform2D::translate(5. * swing, 4. * swing)),
                |pen| {
                    let hand = blob(&[
                        (-16., -4.),
                        (-5., -14.),
                        (1., -34.),
                        (9., -43.),
                        (18., -36.),
                        (16., -15.),
                        (32., -14.),
                        (40., -4.),
                        (37., 8.),
                        (35., 20.),
                        (28., 32.),
                        (10., 36.),
                        (-16., 33.),
                    ]);
                    pen.shape(&hand, i.body, i.line);
                    for (x, y) in [(39., 3.), (37., 14.5), (33., 25.5)] {
                        pen.stroke(
                            &bow(pt(x - 17., y), pt(x - 8., y + 1.5), pt(x - 2., y)),
                            pen.weight * 0.8,
                            i.shade,
                        );
                    }
                    pen.shape(&slab(-42., -9., 21., 47., 7.), i.accent, i.line);
                    pen.fill(&oval(-31.5, 28., 2.6, 2.6), i.accent_shade);
                },
            );
        }
        Reaction::Laugh => {
            pen.with(
                Transform2D::rotate(-0.08 + 0.16 * (act * TAU).sin())
                    .then(Transform2D::translate(0., -3. * swing)),
                |pen| {
                    head(pen, i);
                    for side in [-1., 1.] {
                        let x = side * 17.;
                        pen.stroke(
                            &polyline(&[
                                (x + side * 7., -16.),
                                (x - side * 5., -9.),
                                (x + side * 7., -3.),
                            ]),
                            pen.weight * 1.05,
                            i.face,
                        );
                    }
                    let mut mouth = PathBuilder::new();
                    mouth
                        .move_to(pt(-21., 6.))
                        .quad_to(pt(0., 11.), pt(21., 6.))
                        .cubic_to(pt(20., 36.), pt(-20., 36.), pt(-21., 6.))
                        .close();
                    pen.fill(&mouth.build(), i.face);
                    pen.fill(&oval(0., 23.5, 10., 4.6), i.tongue);
                    for side in [-1., 1.] {
                        let tear =
                            leaf(pt(side * 33., -8.), PI - side * 0.35, 17. + 3. * swing, 12.);
                        pen.shape(&tear, i.accent, i.line);
                    }
                },
            );
        }
        Reaction::Wow => {
            pen.with(Transform2D::translate(0., -4. * swing), |pen| {
                head(pen, i);
                for side in [-1., 1.] {
                    let x = side * 15.;
                    pen.fill(&oval(x, -5., 8., 10.5), i.face);
                    pen.fill(&oval(x - 2.4, -9., 3.2, 3.6), i.shine);
                    pen.stroke(
                        &bow(
                            pt(x - 7., -23. - 3. * swing),
                            pt(x, -28. - 3. * swing),
                            pt(x + 7., -23. - 3. * swing),
                        ),
                        pen.weight * 0.85,
                        i.face,
                    );
                }
                pen.fill(&oval(0., 20., 6.4 + 1.6 * swing, 8.4 + 1.6 * swing), i.face);
                pen.fill(&oval(0., 24., 3.6, 2.8), i.tongue);
            });
        }
        Reaction::Sad => {
            pen.with(Transform2D::rotate(0.10 * swing), |pen| {
                head(pen, i);
                for side in [-1., 1.] {
                    let x = side * 15.;
                    pen.fill(&oval(x, 0., 6., 8.), i.face);
                    pen.fill(&oval(x - 1.8, -3., 2.4, 2.6), i.shine);
                    pen.stroke(
                        &polyline(&[(x - side * 6., -19.), (x + side * 8., -13.)]),
                        pen.weight * 0.9,
                        i.face,
                    );
                }
                pen.stroke(
                    &bow(pt(-9., 22.), pt(0., 13.5), pt(9., 22.)),
                    pen.weight * 0.95,
                    i.face,
                );
                pen.shape(
                    &leaf(pt(22., 6. + 8. * swing), PI, 22., 15.),
                    i.accent,
                    i.line,
                );
            });
        }
        Reaction::Cheer => {
            pen.with(
                Transform2D::rotate_about(-0.14 * swing, pt(-34., 36.)),
                |pen| {
                    let cone = blob(&[
                        (-39., 39.),
                        (-31., 14.),
                        (-20., -13.),
                        (-6., -6.),
                        (13., 13.),
                        (20., 25.),
                        (-6., 34.),
                    ]);
                    pen.shape(&cone, i.body, i.line);
                    pen.stroke(
                        &bow(pt(-28., 8.), pt(-15., 14.), pt(-9., 33.)),
                        pen.weight,
                        i.accent,
                    );
                    pen.stroke(
                        &bow(pt(-34., 22.), pt(-27., 26.), pt(-23., 36.)),
                        pen.weight,
                        i.accent,
                    );
                    pen.with(
                        Transform2D::rotate(PI * 0.25).then(Transform2D::translate(0., 6.)),
                        |pen| pen.shape(&oval(0., 0., 26.5, 8.5), i.shade, i.line),
                    );
                },
            );
            let out = 1. + 0.10 * swing;
            pen.with(
                Transform2D::translate(0., -6.)
                    .then(Transform2D::scale(out, out))
                    .then(Transform2D::translate(0., 6.)),
                |pen| {
                    let mut ribbon = PathBuilder::new();
                    ribbon
                        .move_to(pt(4., -4.))
                        .cubic_to(pt(6., -22.), pt(22., -14.), pt(18., -28.))
                        .cubic_to(pt(16., -38.), pt(26., -42.), pt(31., -39.));
                    pen.stroke(&ribbon.build(), pen.weight * 0.95, i.accent_shade);
                    pen.stroke(
                        &bow(pt(16., 8.), pt(30., -4.), pt(41., 5.)),
                        pen.weight * 0.95,
                        i.shade,
                    );
                    pen.fill(&star(pt(36., -18.), 9.5, 4., 5, 0.), i.accent);
                    pen.fill(&oval(-5., -30., 4.6, 4.6), i.body);
                    pen.fill(&oval(34., 22., 3.8, 3.8), i.accent_shade);
                    pen.fill(&oval(4., -42., 3.4, 3.4), i.accent);
                },
            );
        }
        Reaction::Looking => {
            // Looks one way, then the other.
            let side = if act <= 0. || act >= 1. {
                1.
            } else {
                (act * TAU).cos()
            };
            for x in [-21., 21.] {
                let lid = oval(x, 0., 17.5, 25.);
                pen.shape(&lid, i.shine, i.line);
                pen.fill(&oval(x + side * 6.5, 4., 9., 12.), i.face);
                pen.fill(&oval(x + side * 6.5 - 2.8, -1.5, 3.2, 3.6), i.shine);
                pen.stroke(
                    &bow(pt(x - 12., -34.), pt(x, -40.), pt(x + 12., -34.)),
                    pen.weight * 0.9,
                    i.mark,
                );
            }
        }
        Reaction::Idea => {
            pen.with(Transform2D::translate(0., -2. * swing), |pen| {
                for n in 0..5 {
                    let a = (n as f32 - 2.) * 0.62;
                    let (s, c) = a.sin_cos();
                    let (from, to) = (37., lerp(43., 47., swing));
                    pen.stroke(
                        &polyline(&[(s * from, -6. - c * from), (s * to, -6. - c * to)]),
                        pen.weight * 0.85,
                        i.mark,
                    );
                }
                let bulb = mirrored(&[
                    (0., -33.),
                    (19., -26.),
                    (27., -7.),
                    (19., 10.),
                    (11., 23.),
                    (0., 25.),
                ]);
                pen.shape(&bulb, i.body.mix(i.glow, 0.45 + 0.55 * swing), i.line);
                pen.stroke(
                    &bow(pt(-8., 1.), pt(0., 9.), pt(8., 1.)),
                    pen.weight * 0.7,
                    i.shade,
                );
                pen.fill(&oval(-11., -15., 5., 7.), i.light);
                pen.shape(&slab(-11.5, 22., 23., 9., 3.5), i.accent, i.line);
                pen.shape(&slab(-8., 31., 16., 8., 4.), i.accent_shade, i.line);
            });
        }
        Reaction::Thanks => {
            let stem = bow(pt(0., 42.), pt(-5., 24.), pt(0., 4.));
            pen.stroke(&stem, 5. + pen.weight * 2., i.line);
            for side in [-1., 1.] {
                pen.shape(
                    &leaf(pt(-2., 36.), side * (1.05 - 0.2 * swing), 27., 16.),
                    if side < 0. { i.accent_shade } else { i.accent },
                    i.line,
                );
            }
            pen.stroke(&stem, 5., i.accent_shade);
            pen.with(
                Transform2D::rotate(0.35 * swing).then(Transform2D::translate(0., -11.)),
                |pen| {
                    let petals: Vec<_> = (0..6)
                        .map(|n| {
                            let (s, c) = (TAU * n as f32 / 6.).sin_cos();
                            oval(s * 19., -c * 19., 12., 12.)
                        })
                        .collect();
                    for p in &petals {
                        pen.stroke(p, pen.weight * 2., i.line);
                    }
                    for p in &petals {
                        pen.fill(p, i.body);
                    }
                    pen.fill(&oval(0., 0., 14., 14.), i.glow);
                    for side in [-1., 1.] {
                        pen.fill(&oval(side * 5.2, -2., 2.3, 3.), i.face);
                    }
                    pen.stroke(
                        &bow(pt(-5., 4.), pt(0., 9.), pt(5., 4.)),
                        pen.weight * 0.5,
                        i.face,
                    );
                },
            );
        }
        Reaction::Done => {
            pen.with(Transform2D::rotate(0.26 * swing), |pen| {
                let scallops: Vec<_> = (0..9)
                    .map(|n| {
                        let (s, c) = (TAU * n as f32 / 9.).sin_cos();
                        oval(s * 28., -c * 28., 11.5, 11.5)
                    })
                    .collect();
                for p in &scallops {
                    pen.stroke(p, pen.weight * 2., i.line);
                }
                for p in &scallops {
                    pen.fill(p, i.shade);
                }
                pen.fill(&oval(0., 0., 30., 30.), i.shade);
                pen.fill(&oval(-0.8, -1.2, 27.5, 27.5), i.body);
            });
            pen.stroke(
                &polyline(&[(-13.5, 1.5), (-3.5, 11.5), (15., -10.5)]),
                pen.weight * 1.5,
                i.face,
            );
        }
    }
}

/// Paints `kind` into the square `area`, `act` of the way through its gesture.
pub(crate) fn paint(
    c: &mut Canvas<'_>,
    cache: &GeometryCache,
    area: Rect,
    kind: Reaction,
    act: f32,
    opacity: f32,
    ctx: &UiContext<'_>,
) {
    let inks = kind.inks(ctx.theme);
    let mut digest = Digest::new(kind as u64);
    digest.inks(&inks);
    digest.add((act.clamp(0., 1.) * 60.).round() as u64);
    faded_picture(c, cache, area, digest, opacity, ctx, |frame| {
        centered(frame, area, |pen| draw(pen, kind, &inks, act));
    });
}

/// Starts a frame with the origin in the middle and 100 units across.
pub(crate) fn centered(frame: &mut Frame, area: Rect, draw: impl FnOnce(&mut Pen<'_>)) {
    let unit = area.width.min(area.height) / 100.;
    let weight = (1.35 / unit).clamp(2.4, 5.6);
    let stage = Transform2D::scale(unit, unit)
        .then(Transform2D::translate(area.width * 0.5, area.height * 0.5));
    frame.with_transform(stage, |frame| draw(&mut Pen { frame, weight }));
}

/// Color of the pieces that fly off a reaction.
pub(crate) fn spark(t: &Theme, kind: Reaction, n: usize) -> crate::Color {
    let (a, b) = kind.hues();
    let i = Inks::new(t, a, b);
    match n % 3 {
        0 => data_color(t, a),
        1 => i.accent_shade,
        _ => i.shade,
    }
}
