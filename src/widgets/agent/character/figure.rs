//! The characters themselves: six species built from shared parts.
//!
//! Drawn in a box 100 units wide and 100 tall. The origin is the point on the ground between the
//! feet; `y` grows downwards, so the crown of a character is around `-66`.
use super::ink::{
    Inks, Pen, arc, blob, bow, heart, lerp, mirrored, oval, polyline, pt, slab, star,
};
use super::pose::Pose;
use crate::{
    Point, Size,
    graphics::{Frame, Path, Transform2D},
};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Units across the drawing box.
pub(crate) const BOX: f32 = 108.;
/// Units between the ground line and the lower edge of the box.
pub(crate) const FLOOR: f32 = 6.;

/// Kind of character. All share the same moods; each shows them with its own ears, leaves or lamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Species {
    /// A seed with two leaves on top. The leaves rise and hang with its mood.
    #[default]
    Sprout,
    /// A round moth with feathery antennae and folded wings.
    Moth,
    /// A small cloud with a curl. It takes the second color of a name whose first is brownish.
    Puff,
    /// A deep-sea fellow with one tooth and a lamp that lights up while it thinks.
    Glimmer,
    /// Tall, with long tufted ears and a tail.
    Tuft,
    /// A stone with a cap of moss and a flower.
    Pebble,
}
impl Species {
    /// Every species.
    pub const ALL: [Self; 6] = [
        Self::Sprout,
        Self::Moth,
        Self::Puff,
        Self::Glimmer,
        Self::Tuft,
        Self::Pebble,
    ];
    /// Name for a menu.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Sprout => "Sprout",
            Self::Moth => "Moth",
            Self::Puff => "Puff",
            Self::Glimmer => "Glimmer",
            Self::Tuft => "Tuft",
            Self::Pebble => "Pebble",
        }
    }
    /// The species an agent's name always gets.
    #[must_use]
    pub fn for_name(name: &str) -> Self {
        let pick = super::ink::chance(super::ink::seed_of(name), 7) * Self::ALL.len() as f32;
        Self::ALL[(pick as usize).min(Self::ALL.len() - 1)]
    }
    /// How much higher a figure stands behind an edge, so that every face clears it.
    pub(crate) fn peek_rise(self) -> f32 {
        (self.body().face + 36.).clamp(0., 9.)
    }
    fn body(self) -> Body {
        match self {
            Self::Sprout => Body {
                face: -30.,
                eye: 11.,
                shoulder: pt(25., -24.),
                foot: 11.,
                crown: -66.,
            },
            Self::Moth => Body {
                face: -33.,
                eye: 11.5,
                shoulder: pt(27., -24.),
                foot: 11.,
                crown: -62.,
            },
            Self::Puff => Body {
                face: -28.,
                eye: 11.5,
                shoulder: pt(28.5, -20.),
                foot: 12.,
                crown: -60.,
            },
            Self::Glimmer => Body {
                face: -30.,
                eye: 13.,
                shoulder: pt(29., -22.),
                foot: 12.,
                crown: -58.,
            },
            Self::Tuft => Body {
                face: -36.,
                eye: 10.5,
                shoulder: pt(22.5, -25.),
                foot: 10.5,
                crown: -61.,
            },
            Self::Pebble => Body {
                face: -26.,
                eye: 13.,
                shoulder: pt(31., -18.),
                foot: 13.,
                crown: -50.,
            },
        }
    }
    /// Closed outlines that together make the silhouette of the body.
    fn outline(self) -> Vec<Path> {
        match self {
            Self::Sprout => vec![mirrored(&[
                (0., -66.),
                (13., -62.),
                (21.5, -48.),
                (28., -28.),
                (25., -9.),
                (11., -1.5),
                (0., -1.),
            ])],
            Self::Moth => vec![mirrored(&[
                (0., -62.),
                (16.5, -58.),
                (28., -42.),
                (29., -22.),
                (21., -6.),
                (9., -1.),
                (0., -0.5),
            ])],
            Self::Puff => vec![
                oval(-19., -14.5, 14., 13.5),
                oval(19., -14.5, 14., 13.5),
                oval(0., -13., 17., 12.5),
                oval(-17.5, -31., 15.5, 15.5),
                oval(16.5, -33., 16., 16.),
                oval(-3., -44.5, 16., 15.5),
                oval(0., -27., 18., 20.),
            ],
            Self::Glimmer => vec![mirrored(&[
                (0., -58.),
                (17., -55.),
                (29.5, -40.),
                (31.5, -21.),
                (22., -5.),
                (9., -1.),
                (0., -0.5),
            ])],
            Self::Tuft => vec![mirrored(&[
                (0., -61.),
                (14., -58.),
                (22.5, -45.),
                (25., -25.),
                (21.5, -7.),
                (10., -1.),
                (0., -0.5),
            ])],
            Self::Pebble => vec![blob(&[
                (-2., -50.),
                (16., -48.),
                (30., -35.),
                (33.5, -17.),
                (25., -3.),
                (0., -0.5),
                (-25., -3.),
                (-33.5, -16.),
                (-30.5, -33.),
                (-19., -46.),
            ])],
        }
    }
}

/// Where the shared parts sit on a species.
struct Body {
    /// Height of the eye line.
    face: f32,
    /// Eyes from the middle.
    eye: f32,
    /// Right shoulder; the left one mirrors it.
    shoulder: Point,
    foot: f32,
    crown: f32,
}

/// Transform that keeps `(0, y)` in place while scaling and turning.
fn about(y: f32, turn: f32, sx: f32, sy: f32) -> Transform2D {
    Transform2D::translate(0., -y)
        .then(Transform2D::scale(sx, sy))
        .then(Transform2D::rotate(turn))
        .then(Transform2D::translate(0., y))
}

/// Starts a frame whose units are hundredths of `size`, with the origin on the ground.
pub(crate) fn staged(frame: &mut Frame, size: Size, draw: impl FnOnce(&mut Pen<'_>)) {
    let unit = size.width.min(size.height) / BOX;
    // Below a pixel and a half an outline turns to haze, so small figures get a bolder one.
    let weight = (1.5 / unit).clamp(1.5, 3.2);
    let stage = Transform2D::scale(unit, unit).then(Transform2D::translate(
        size.width * 0.5,
        size.height - FLOOR * unit,
    ));
    frame.with_transform(stage, |frame| draw(&mut Pen { frame, weight }));
}

/// Draws one character with everything it holds. Without `whole` the arms are left to the caller.
pub(crate) fn draw(
    pen: &mut Pen<'_>,
    species: Species,
    i: &Inks,
    p: &Pose,
    detail: bool,
    whole: bool,
) {
    let body = species.body();
    // The shadow stays on the ground and shrinks as the feet leave it.
    let near = 1. - (p.hop / 30.).clamp(0., 0.5);
    pen.fill(
        &oval(0., 0.8, 25. * near * (1. + p.squash), 3.6 * near),
        i.ground,
    );
    let pose =
        about(0., p.lean, 1. + p.squash, 1. - p.squash).then(Transform2D::translate(0., -p.hop));
    pen.with(pose, |pen| {
        behind(pen, species, i, p);
        for side in [-1., 1.] {
            foot(pen, i, side * body.foot, p);
        }
        torso(pen, species, i, p, detail);
        crown(pen, species, &body, i, p, detail);
        // Hands never hide the face: it is what people read.
        if whole {
            arm(pen, i, &body, -1., pt(p.hand_lx, p.hand_ly));
            arm(pen, i, &body, 1., pt(p.hand_rx, p.hand_ry));
        }
        face(pen, species, &body, i, p, detail);
        if p.laptop > 0.01 {
            laptop(pen, i, p);
        }
    });
    props(pen, &body, i, p);
}

fn foot(pen: &mut Pen<'_>, i: &Inks, x: f32, p: &Pose) {
    // Feet hang a little while in the air.
    let y = -1.8 + (p.hop * 0.12).min(1.4);
    pen.shape(&oval(x, y, 6.6, 3.4), i.shade, i.line);
}

fn torso(pen: &mut Pen<'_>, species: Species, i: &Inks, p: &Pose, detail: bool) {
    let parts = species.outline();
    for part in &parts {
        pen.stroke(part, pen.weight * 2., i.line);
    }
    for part in &parts {
        pen.fill(part, i.shade);
    }
    // The lit side: the same silhouette, a little smaller and up to the left.
    let lit = about(-34., 0., 0.93, 0.93).then(Transform2D::translate(-1.4, -1.9));
    pen.with(lit, |pen| {
        for part in &parts {
            pen.fill(part, i.body);
        }
    });
    let shift = p.look_x * 1.6;
    match species {
        Species::Pebble => {
            if detail {
                for (x, y, r) in [
                    (-20., -12., 1.5),
                    (-15., -8.5, 1.),
                    (19., -10., 1.3),
                    (23.5, -15., 0.9),
                    (6., -7., 1.1),
                ] {
                    pen.fill(&oval(x, y, r, r * 0.9), i.shade);
                }
            }
        }
        Species::Puff => {
            if detail {
                pen.stroke(
                    &arc(pt(-20., -15.), 8., FRAC_PI_2, FRAC_PI_2 * 0.9),
                    1.6,
                    i.shade,
                );
            }
        }
        Species::Glimmer => {
            pen.fill(&oval(shift, -9., 15., 6.5), i.light);
            if detail {
                for (x, y) in [(-9., -50.), (-4.5, -53.), (-13., -46.5)] {
                    pen.fill(&oval(x, y, 1.3, 1.3), i.light);
                }
            }
        }
        Species::Moth => {
            pen.fill(&oval(shift, -10., 14.5, 7.5), i.light);
            if detail {
                for y in [-12.5, -8.] {
                    pen.stroke(
                        &bow(pt(shift - 7., y), pt(shift, y + 2.6), pt(shift + 7., y)),
                        1.4,
                        i.body,
                    );
                }
            }
        }
        Species::Sprout | Species::Tuft => {
            pen.fill(&oval(shift, -10.5, 13.5, 7.8), i.light);
        }
    }
}

/// Parts behind the body: wings, tail, fins.
fn behind(pen: &mut Pen<'_>, species: Species, i: &Inks, p: &Pose) {
    match species {
        Species::Moth => {
            let open = 0.10 * p.lift + 0.08 * p.sway;
            for side in [-1., 1.] {
                let turn = Transform2D::rotate_about(-side * open, pt(side * 16., -32.));
                pen.with(turn, |pen| {
                    let flip = |points: &[(f32, f32)]| {
                        blob(&points.iter().map(|q| (q.0 * side, q.1)).collect::<Vec<_>>())
                    };
                    let lower = flip(&[
                        (14., -25.),
                        (28., -21.),
                        (35., -12.),
                        (28., -5.),
                        (16., -9.),
                    ]);
                    pen.shape(&lower, i.accent_shade, i.line);
                    let upper = flip(&[
                        (14., -44.),
                        (30., -52.),
                        (40., -42.),
                        (34., -25.),
                        (16., -21.),
                    ]);
                    pen.shape(&upper, i.accent, i.line);
                    pen.fill(&oval(side * 32.6, -40., 4.2, 5.), i.light);
                    pen.fill(&oval(side * 33., -39.6, 2., 2.5), i.accent_shade);
                });
            }
        }
        Species::Tuft => {
            // A round tail that bobs with the mood.
            let (x, y) = (28. + p.sway * 1.5, -11. - 2. * p.lift);
            let puffs = [
                (0., 0., 8.5),
                (5., -5.5, 5.5),
                (6.2, 2.5, 5.2),
                (-1., -7., 5.5),
            ];
            let puffs = puffs.map(|(dx, dy, r)| oval(x + dx, y + dy, r, r));
            for puff in &puffs {
                pen.stroke(puff, pen.weight * 2., i.line);
            }
            for puff in &puffs {
                pen.fill(puff, i.accent);
            }
        }
        Species::Glimmer => {
            for side in [-1., 1.] {
                let turn = side * (0.18 * p.sway - 0.28 * p.lift);
                pen.with(
                    Transform2D::rotate_about(turn, pt(side * 28., -28.)),
                    |pen| {
                        let fin = blob(
                            &[
                                (24., -34.),
                                (36., -38.),
                                (40., -29.),
                                (35., -20.),
                                (24., -20.),
                            ]
                            .map(|q| (q.0 * side, q.1)),
                        );
                        pen.shape(&fin, i.accent, i.line);
                        for (y, end) in [(-33., -34.5), (-28., -27.5)] {
                            pen.stroke(
                                &polyline(&[(side * 32., y), (side * 36.5, end)]),
                                1.3,
                                i.accent_shade,
                            );
                        }
                    },
                );
            }
        }
        _ => {}
    }
}

/// What stands on the head and carries the mood.
fn crown(pen: &mut Pen<'_>, species: Species, body: &Body, i: &Inks, p: &Pose, detail: bool) {
    let top = body.crown;
    // Turning the head moves what is on top of it the other way.
    let x = -p.look_x * 1.8;
    // `0` raised, `1` hanging.
    let hang = (1. - p.lift) * 0.5;
    // What stands at the right gives way to a balloon there, so the head looks cocked.
    let aside = p.thought.max(p.alert).max(p.question).clamp(0., 1.);
    let hangs = [hang, lerp(hang, hang.max(0.82), aside)];
    match species {
        Species::Sprout => {
            let tip = pt(x + 1.5 + p.sway * 3., top - 9. + hang * 3.);
            let stem = bow(pt(0., top + 2.5), pt(-1., top - 4.), tip);
            pen.stroke(&stem, 2.6 + pen.weight * 2., i.line);
            for side in [-1., 1.] {
                let angle = side * lerp(0.62, 2.05, hang) + p.sway * 0.3;
                let long = if side < 0. { 19. } else { 22. };
                let shape = super::ink::leaf(tip, angle, long, 11.5);
                pen.shape(
                    &shape,
                    if side < 0. { i.accent_shade } else { i.accent },
                    i.line,
                );
                let (s, c) = angle.sin_cos();
                pen.stroke(
                    &polyline(&[
                        (tip.x + s * 4., tip.y - c * 4.),
                        (tip.x + s * long * 0.68, tip.y - c * long * 0.68),
                    ]),
                    1.2,
                    if side < 0. { i.accent } else { i.accent_shade },
                );
            }
            pen.stroke(&stem, 2.6, i.accent_shade);
        }
        Species::Moth => {
            // Antennae are too thin to fold: the one beside a balloon stands up instead.
            let hangs = [hang, lerp(hang, 0.08, aside)];
            for (side, hang) in [-1., 1.].into_iter().zip(hangs) {
                let root = pt(side * 7. + x * 0.5, top + 3.5);
                let end = pt(
                    side * lerp(13., 25., hang) + x + p.sway * 3.,
                    top + lerp(-21., -3., hang),
                );
                let bend = pt(side * lerp(6., 15., hang) + x, top - lerp(15., 17., hang));
                let stalk = bow(root, bend, end);
                pen.stroke(&stalk, 2. + pen.weight * 2., i.line);
                pen.stroke(&stalk, 2., i.shade);
                // The feather follows the last stretch of the stalk.
                let (dx, dy) = (end.x - bend.x, end.y - bend.y);
                let angle = dx.atan2(-dy);
                let back = pt(end.x - dx * 0.75, end.y - dy * 0.75);
                let feather = super::ink::leaf(back, angle, 16.5, 9.5);
                pen.shape(&feather, i.accent, i.line);
                let (s, c) = angle.sin_cos();
                pen.stroke(
                    &polyline(&[(back.x, back.y), (back.x + s * 12., back.y - c * 12.)]),
                    1.3,
                    i.accent_shade,
                );
            }
        }
        Species::Puff => {
            let sway = p.sway * 2. + x;
            let drop = hang * 5.;
            let mut curl = crate::graphics::PathBuilder::new();
            curl.move_to(pt(-5., top + 4.))
                .cubic_to(
                    pt(-6. + sway, top - 10. + drop),
                    pt(9. + sway, top - 15. + drop),
                    pt(11. + sway, top - 6. + drop),
                )
                .cubic_to(
                    pt(12. + sway, top - 0.5 + drop),
                    pt(4. + sway, top - 0.5 + drop),
                    pt(5. + sway, top - 5. + drop),
                );
            let curl = curl.build();
            pen.stroke(&curl, 4.6 + pen.weight * 2., i.line);
            pen.stroke(&curl, 4.6, i.body);
            pen.fill(&oval(-5., top + 7., 6.5, 5.), i.body);
        }
        Species::Glimmer => {
            let lamp = pt(
                x - lerp(12., 26., hang) + p.sway * 3.,
                top + lerp(-21., 1., hang),
            );
            let stalk = bow(
                pt(-1., top + 3.),
                pt(x + lerp(1., -11., hang), top - lerp(24., 19., hang)),
                lamp,
            );
            pen.stroke(&stalk, 2.6 + pen.weight * 2., i.line);
            pen.stroke(&stalk, 2.6, i.shade);
            let glow = p.glow.clamp(0., 1.);
            if glow > 0. {
                for (r, a) in [(13.5, 0.30), (9.6, 0.45)] {
                    pen.fill(
                        &oval(
                            lamp.x,
                            lamp.y,
                            r * (0.7 + 0.3 * glow),
                            r * (0.7 + 0.3 * glow),
                        ),
                        i.glow.with_alpha(a * glow),
                    );
                }
            }
            pen.shape(
                &oval(lamp.x, lamp.y, 5.6, 5.6),
                i.light.mix(i.glow, glow),
                i.line,
            );
            pen.fill(&oval(lamp.x - 1.7, lamp.y - 1.9, 1.6, 1.4), i.shine);
        }
        Species::Tuft => {
            for (side, hang) in [-1., 1.].into_iter().zip(hangs) {
                let root = pt(side * 11.5 + x * 0.4, top + 6.);
                let turn = side * lerp(0.16, 2.35, hang) + p.sway * 0.14;
                pen.with(
                    Transform2D::translate(-root.x, -root.y)
                        .then(Transform2D::rotate(turn))
                        .then(Transform2D::translate(root.x, root.y)),
                    |pen| {
                        // Narrow at the root and broad at the end, like a paddle.
                        let ear = |k: f32, up: f32| {
                            blob(&[
                                (root.x - 3.4 * k, root.y - up),
                                (root.x - 6.6 * k, root.y - 17.),
                                (root.x - 6.2 * k, root.y - 20. - 6. * k),
                                (root.x, root.y - 21. - 9.5 * k),
                                (root.x + 6.2 * k, root.y - 20. - 6. * k),
                                (root.x + 6.6 * k, root.y - 17.),
                                (root.x + 3.4 * k, root.y - up),
                            ])
                        };
                        pen.shape(&ear(1., 0.), i.body, i.line);
                        pen.fill(&ear(0.56, 7.), i.accent);
                    },
                );
            }
            // The skull covers where the ears grow out.
            pen.fill(&oval(-0.8, top + 10.5, 15.5, 8.), i.body);
            if detail {
                for (dx, long) in [(-5., 4.5), (0., 6.5), (5., 4.5)] {
                    let dx = dx + x * -0.8;
                    pen.stroke(
                        &polyline(&[(dx, top + 4.), (dx * 0.8, top + 4. + long)]),
                        2.2,
                        i.accent,
                    );
                }
            }
        }
        Species::Pebble => {
            let moss = blob(&[
                (-23., top + 7.5),
                (-15., top - 2.),
                (-2., top - 5.5),
                (13., top - 4.),
                (24., top + 6.),
                (19., top + 9.5),
                (13.5, top + 7.),
                (8., top + 11.),
                (1.5, top + 8.),
                (-5., top + 11.5),
                (-11., top + 8.),
                (-17.5, top + 11.5),
            ]);
            pen.shape(&moss, i.accent, i.line);
            if detail {
                for (mx, my) in [(-12., 1.), (-2., -1.), (9., 1.), (15., 4.)] {
                    pen.stroke(
                        &bow(
                            pt(mx - 2., top + my + 1.),
                            pt(mx, top + my - 1.4),
                            pt(mx + 2., top + my + 1.),
                        ),
                        1.3,
                        i.accent_shade,
                    );
                }
            }
            let bloom = pt(
                -5. - lerp(0., 16., hang) + x + p.sway * 3.,
                top + lerp(-21., -2., hang),
            );
            let stem = bow(
                pt(-3., top - 4.),
                pt(-lerp(3., 9., hang), top - lerp(16., 22., hang)),
                bloom,
            );
            pen.stroke(&stem, 2. + pen.weight * 1.6, i.line);
            pen.stroke(&stem, 2., i.accent_shade);
            let petals: Vec<Path> = (0..5)
                .map(|k| {
                    let (s, c) = (TAU * k as f32 / 5. + p.sway * 0.3).sin_cos();
                    oval(bloom.x + s * 4.4, bloom.y - c * 4.4, 3.5, 3.5)
                })
                .collect();
            for petal in &petals {
                pen.stroke(petal, pen.weight * 2., i.line);
            }
            for petal in &petals {
                pen.fill(petal, i.shine);
            }
            pen.fill(&oval(bloom.x, bloom.y, 2.9, 2.9), i.glow);
        }
    }
}

fn face(pen: &mut Pen<'_>, species: Species, body: &Body, i: &Inks, p: &Pose, detail: bool) {
    // The whole face slides toward what it looks at; the eyes lead and the far one narrows, so
    // the head seems to turn.
    let (gx, gy) = (p.look_x.clamp(-1.2, 1.2), p.look_y.clamp(-1.2, 1.2));
    // A low face looks over the laptop, not through it.
    let over = (body.face + 30.).max(0.) * p.laptop.clamp(0., 1.);
    // Moss leaves less forehead to look up with.
    let mossy = species == Species::Pebble;
    let up = if mossy && gy < 0. { gy * 0.3 } else { gy };
    let (fx, fy) = (gx * 4.6, body.face - over + up * 3.6);
    let cheeks = p.cheeks.clamp(0., 1.);
    if cheeks > 0.02 {
        for side in [-1., 1.] {
            pen.fill(
                &oval(fx * 0.8 + side * (body.eye + 6.8), fy + 7.4, 4.6, 2.9),
                i.blush.with_alpha(0.62 * cheeks),
            );
        }
    }
    for (side, open, tilt, raise) in [
        (-1., p.open_l, p.tilt_l, p.raise_l),
        (1., p.open_r, p.tilt_r, p.raise_r),
    ] {
        let far = 1. - 0.16 * (gx * side).max(0.);
        let at = pt(
            fx + gx * 1.7 + side * body.eye * (1. - 0.05 * gx.abs()),
            fy + gy * 1.3,
        );
        eye(pen, i, at, open, p, far);
        if p.brow > 0.02 {
            let (dx, y) = (
                4.6 * far,
                at.y - if mossy {
                    8.8 + raise * 0.4
                } else {
                    10.6 + raise
                },
            );
            let rise = -tilt * side * 9.;
            pen.stroke(
                &bow(
                    pt(at.x - dx, y + rise * 0.5),
                    pt(at.x, y - 1.5),
                    pt(at.x + dx, y - rise * 0.5),
                ),
                2.3 * p.brow.min(1.),
                i.face.with_alpha(p.brow),
            );
        }
    }
    mouth(
        pen,
        species,
        i,
        pt(fx * 1.05 + p.mouth_x, fy + 6.2),
        p,
        detail,
    );
}

fn eye(pen: &mut Pen<'_>, i: &Inks, at: Point, open: f32, p: &Pose, far: f32) {
    if open < 0.16 {
        // Closed: a lash line that bends with the mood.
        let half = 5. * far;
        let depth = -p.bend * 5.4 - if p.bend.abs() < 0.3 { -2. } else { 0. };
        pen.stroke(
            &bow(
                pt(at.x - half, at.y - depth * 0.28),
                pt(at.x, at.y + depth * 0.72),
                pt(at.x + half, at.y - depth * 0.28),
            ),
            2.7,
            i.face,
        );
        return;
    }
    let (rx, ry) = (4.7 * p.wide * far, 6.3 * p.wide * open.min(1.1));
    pen.fill(&oval(at.x, at.y, rx, ry), i.face);
    if ry > 2.4 {
        let light = pt(
            at.x - 1.4 * far + p.look_x * 0.9,
            at.y - ry * 0.36 + p.look_y * 0.7,
        );
        pen.fill(
            &oval(
                light.x,
                light.y,
                1.85 * p.wide,
                1.95 * p.wide * open.min(1.),
            ),
            i.shine,
        );
        pen.fill(
            &oval(
                at.x + 1.5 * far + p.look_x * 0.5,
                at.y + ry * 0.42,
                0.95,
                0.9,
            ),
            i.shine.with_alpha(0.75),
        );
    }
}

fn mouth(pen: &mut Pen<'_>, species: Species, i: &Inks, at: Point, p: &Pose, detail: bool) {
    let half = 5. * p.mouth_w.max(0.1);
    let curve = p.smile * 5.;
    if p.mouth_open > 0.08 {
        let deep = p.mouth_open * 9.5;
        let top = at.y - curve * 0.25;
        let mut path = crate::graphics::PathBuilder::new();
        path.move_to(pt(at.x - half, top))
            .quad_to(pt(at.x, top + curve * 0.45), pt(at.x + half, top))
            .cubic_to(
                pt(at.x + half * 0.95, top + deep * 1.15),
                pt(at.x - half * 0.95, top + deep * 1.15),
                pt(at.x - half, top),
            )
            .close();
        let path = path.build();
        pen.stroke(&path, 1.6, i.face);
        pen.fill(&path, i.face);
        if deep > 4.4 {
            pen.fill(
                &oval(at.x, top + deep * 0.66, half * 0.46, deep * 0.17),
                i.tongue,
            );
        }
    } else {
        let waver = p.waver * 2.4;
        let mut path = crate::graphics::PathBuilder::new();
        let y = at.y - curve * 0.3;
        path.move_to(pt(at.x - half, y + waver * 0.4)).cubic_to(
            pt(at.x - half * 0.45, y + curve * 0.85 - waver * 1.8),
            pt(at.x + half * 0.45, y + curve * 0.85 + waver * 1.8),
            pt(at.x + half, y - waver * 0.4),
        );
        pen.stroke(&path.build(), 2.3, i.face);
    }
    if species == Species::Glimmer && detail && p.smile > 0.2 {
        // One proud tooth.
        let x = at.x + half * 0.42;
        let y = at.y
            + if p.mouth_open > 0.08 {
                0.3
            } else {
                curve * 0.18
            };
        let mut tooth = crate::graphics::PathBuilder::new();
        tooth
            .move_to(pt(x - 1.7, y))
            .line_to(pt(x + 1.7, y - 0.5))
            .line_to(pt(x + 0.1, y + 3.3))
            .close();
        let tooth = tooth.build();
        pen.stroke(&tooth, 0.7, i.shine);
        pen.fill(&tooth, i.shine);
    }
}

fn arm(pen: &mut Pen<'_>, i: &Inks, body: &Body, side: f32, hand: Point) {
    const WIDTH: f32 = 7.2;
    let root = pt(side * (body.shoulder.x - 1.6), body.shoulder.y);
    let end = pt(side * (body.shoulder.x + hand.x), body.shoulder.y + hand.y);
    // The elbow gives way outwards, more when the hand is close.
    let (dx, dy) = (end.x - root.x, end.y - root.y);
    let slack = (17. - dx.hypot(dy)).max(0.) * 0.55;
    let elbow = pt(
        (root.x + end.x) * 0.5 + side * (2. + slack * 0.6),
        (root.y + end.y) * 0.5 + slack * 0.5,
    );
    let limb = bow(root, elbow, end);
    pen.stroke(&limb, WIDTH + pen.weight * 2., i.line);
    pen.stroke(&limb, WIDTH, i.body);
    // The shoulder flows into the body instead of ending in an outline.
    pen.fill(
        &oval(
            root.x - side * 2.2,
            root.y + 0.4,
            4.,
            WIDTH * 0.5 + pen.weight,
        ),
        i.body,
    );
}

/// Two hands on an edge at the height `edge`. `up` lets them take hold, `cover` lifts them over
/// the eyes.
pub(crate) fn paws(pen: &mut Pen<'_>, species: Species, i: &Inks, edge: f32, up: f32, cover: f32) {
    if up < 0.02 {
        return;
    }
    for (side, at) in paw_places(species, edge, cover) {
        let (rx, ry) = (
            lerp(7.4, 9.4, cover) * lerp(0.6, 1., up),
            lerp(5.6, 8.8, cover) * up,
        );
        pen.slim(up, |pen| {
            pen.shape(&oval(at.x, at.y, rx, ry), i.body, i.line);
        });
        // Two creases make three fingers.
        for x in [-0.32, 0.32] {
            let (top, end) = if cover > 0.5 {
                (at.y - ry * 0.86, at.y - ry * 0.3)
            } else {
                (at.y + ry * 0.2, at.y + ry * 0.8)
            };
            let x = at.x + rx * x * side;
            pen.stroke(
                &polyline(&[(x, top), (x, end)]),
                pen.weight * 0.6 * up,
                i.line,
            );
        }
    }
}

fn paw_places(species: Species, edge: f32, cover: f32) -> [(f32, Point); 2] {
    let body = species.body();
    [-1., 1.].map(|side| {
        let rest = pt(side * 20.5, edge + 0.5);
        let eyes = pt(side * (body.eye - 0.6), body.face - 0.5);
        let at = pt(lerp(rest.x, eyes.x, cover), lerp(rest.y, eyes.y, cover));
        (side, at)
    })
}

/// The arms behind lifted [`paws`]. They come from below the edge and are cut off there.
pub(crate) fn forearms(pen: &mut Pen<'_>, species: Species, i: &Inks, edge: f32, cover: f32) {
    for (side, at) in paw_places(species, edge, cover) {
        let limb = bow(
            pt(side * 25., edge + 8.),
            pt(side * 26., (edge + at.y) * 0.5),
            at,
        );
        pen.stroke(&limb, 7. + pen.weight * 2., i.line);
        pen.stroke(&limb, 7., i.body);
    }
}

fn laptop(pen: &mut Pen<'_>, i: &Inks, p: &Pose) {
    let k = p.laptop.min(1.);
    pen.with(about(0., 0., k, k), |pen| {
        let case = i.paper.mix(i.mark, 0.22);
        pen.shape(&slab(-15.5, -14.5, 31., 14., 3.), case, i.line);
        pen.shape(
            &slab(-19.5, -2.6, 39., 3.8, 1.9),
            i.paper.mix(i.mark, 0.38),
            i.line,
        );
        pen.fill(&star(pt(0., -7.9), 3.6, 1.5, 4, 0.), i.paper);
    });
}

/// Round glyph balloon used by the thought and the call for attention.
fn balloon(pen: &mut Pen<'_>, i: &Inks, size: f32, draw: impl FnOnce(&mut Pen<'_>)) {
    let center = pt(37., -80.);
    pen.with(
        Transform2D::translate(-28., 66.)
            .then(Transform2D::scale(size, size))
            .then(Transform2D::translate(30., -69.)),
        |pen| {
            pen.slim(size, |pen| {
                let body = oval(center.x, center.y, 11.3, 10.4);
                pen.stroke(&body, pen.weight * 2., i.mark);
                pen.fill(&body, i.paper);
                draw(pen);
            });
        },
    );
}

/// What floats around a character. Every state that matters has its own sign, so nothing depends
/// on movement or color.
fn props(pen: &mut Pen<'_>, body: &Body, i: &Inks, p: &Pose) {
    // Between two poses the old sign is gone before the new one grows, so they never overlap.
    let grown = |k: f32| (k.min(1.) * 2. - 1.).max(0.);
    let p = &Pose {
        thought: grown(p.thought),
        alert: grown(p.alert),
        question: grown(p.question),
        snooze: grown(p.snooze),
        sound: grown(p.sound),
        sweat: grown(p.sweat),
        sparkle: grown(p.sparkle),
        hearts: grown(p.hearts),
        ..*p
    };
    if p.thought > 0.04 {
        let k = p.thought;
        for (x, y, r) in [(24., -63., 1.6), (28.5, -68.5, 2.4)] {
            let r = (r + pen.weight * 0.4) * k;
            pen.fill(&oval(x, y, r, r), i.mark);
        }
        balloon(pen, i, k, |pen| {
            for n in 0..3 {
                // One dot after the other swells.
                let d = (p.beat * 3. - n as f32).rem_euclid(3.);
                let on = if d < 1. { (d * PI).sin() } else { 0. };
                let r = 1.6 + 0.9 * on;
                pen.fill(
                    &oval(37. + (n as f32 - 1.) * 6., -80. - on * 1.2, r, r),
                    i.mark,
                );
            }
        });
    }
    if p.alert > 0.04 {
        balloon(pen, i, p.alert, |pen| {
            // The tail points back at the speaker.
            let tail = polyline(&[(27.5, -76.), (25.4, -67.), (33., -71.6)]);
            pen.stroke(&tail, pen.weight * 2., i.mark);
            pen.fill(&tail, i.paper);
            pen.fill(&oval(37., -80., 10.6, 9.7), i.paper);
            pen.stroke(&polyline(&[(37., -85.4), (37., -79.4)]), 3., i.mark);
            pen.fill(&oval(37., -74.6, 1.75, 1.75), i.mark);
        });
    }
    if p.question > 0.01 {
        let k = p.question;
        pen.with(
            Transform2D::scale(k, k)
                .then(Transform2D::rotate(0.18))
                .then(Transform2D::translate(38.5, -75.)),
            |pen| {
                let mut path = crate::graphics::PathBuilder::new();
                path.move_to(pt(-5., -8.6))
                    .cubic_to(pt(-4.6, -15.6), pt(6.4, -15.4), pt(5.2, -8.4))
                    .cubic_to(pt(4.6, -4.4), pt(0., -4.6), pt(0., 0.2));
                pen.stroke(&path.build(), 3.4 * k, i.mark);
                pen.fill(&oval(0., 6.2, 2.1, 2.1), i.mark);
            },
        );
    }
    if p.snooze > 0.01 {
        // Three letters drift up, each a little larger; the pattern repeats without a jump.
        for n in 0..3 {
            let t = (n as f32 + p.beat) / 3.;
            let k = lerp(0.45, 1.05, t) * p.snooze;
            let fade = (t * 5.).min(1.) * ((1. - t) * 4.).min(1.);
            let at = pt(
                26. + t * 15. + 1.6 * (t * TAU).sin(),
                body.crown + 9. - t * 30.,
            );
            let w = 4.4 * k;
            pen.stroke(
                &polyline(&[
                    (at.x - w, at.y - w),
                    (at.x + w, at.y - w),
                    (at.x - w, at.y + w),
                    (at.x + w, at.y + w),
                ]),
                2.5 * lerp(0.8, 1.05, t) * p.snooze,
                i.mark.with_alpha(fade),
            );
        }
    }
    if p.sound > 0.01 {
        let center = pt(24., -54.);
        for n in 0..3 {
            // Arriving, so the outer arc lights first.
            let d = (p.beat * 3. - (2 - n) as f32).rem_euclid(3.);
            let on = if d < 1. { (d * PI).sin() } else { 0. };
            pen.stroke(
                &arc(center, 7. + 5. * n as f32, -PI * 0.25 - 0.62, 1.24),
                2.3,
                i.mark.with_alpha(p.sound * lerp(0.55, 1., on)),
            );
        }
    }
    if p.sweat > 0.01 {
        let k = p.sweat;
        let at = pt(body.shoulder.x + 4., body.face - 17.);
        let mut drop = crate::graphics::PathBuilder::new();
        drop.move_to(pt(at.x, at.y - 7. * k))
            .cubic_to(
                pt(at.x + 6.6 * k, at.y + 1.5 * k),
                pt(at.x + 3.6 * k, at.y + 5. * k),
                pt(at.x, at.y + 5. * k),
            )
            .cubic_to(
                pt(at.x - 3.6 * k, at.y + 5. * k),
                pt(at.x - 6.6 * k, at.y + 1.5 * k),
                pt(at.x, at.y - 7. * k),
            )
            .close();
        pen.slim(k, |pen| pen.shape(&drop.build(), i.light, i.line));
    }
    if p.sparkle > 0.01 {
        for (n, (x, y, r)) in [
            (-38., -66., 6.4),
            (39., -74., 7.4),
            (-30., -86., 4.),
            (43., -52., 4.2),
        ]
        .into_iter()
        .enumerate()
        {
            let pulse = 0.86 + 0.14 * (TAU * (p.beat + n as f32 * 0.25)).cos();
            let r = r * pulse * p.sparkle;
            pen.slim(p.sparkle, |pen| {
                pen.shape(&star(pt(x, y), r, r * 0.34, 4, 0.), i.glow, i.line);
            });
        }
    }
    if p.hearts > 0.01 {
        for (n, (x, y, size)) in [(-31., -62., 9.), (34., -70., 11.5), (25., -87., 7.)]
            .into_iter()
            .enumerate()
        {
            let rise = 5. * ((p.beat + n as f32 * 0.2).min(1.));
            pen.slim(p.hearts, |pen| {
                pen.shape(&heart(pt(x, y - rise), size * p.hearts), i.blush, i.line);
            });
        }
    }
}
