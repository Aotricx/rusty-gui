//! Short straight strokes against the exact area of each pixel they cover, worked out here
//! without the rasterizer: every cap, level, upright and slanting, between pixels,
//! translucent, turned, scaled and clipped.
use rusty_gui::graphics::{Frame, LineCap, Path, PathBuilder, Stroke};
use rusty_gui::scene::ImageData;
use rusty_gui::{Color, Point, Rect, Size, Transform2D};

fn alpha(image: &ImageData, x: u32, y: u32) -> u8 {
    image.rgba()[(y * image.width() + x) as usize * 4 + 3]
}

/// Keeps the part of a convex shape on the side of a line where `side` is not negative.
fn keep(shape: &[[f64; 2]], side: impl Fn([f64; 2]) -> f64) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for (i, &b) in shape.iter().enumerate() {
        let a = shape[(i + shape.len() - 1) % shape.len()];
        let (u, v) = (side(a), side(b));
        if (u < 0.) != (v < 0.) {
            let t = u / (u - v);
            out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
        }
        if v >= 0. {
            out.push(b);
        }
    }
    out
}

fn area(shape: &[[f64; 2]]) -> f64 {
    let twice: f64 = (0..shape.len())
        .map(|i| {
            let (a, b) = (shape[i], shape[(i + 1) % shape.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    twice.abs() * 0.5
}

/// The outline of one stroked line, in its own units.
fn pen(a: Point, b: Point, width: f32, cap: LineCap) -> Vec<Point> {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx.hypot(dy);
    let r = width * 0.5;
    let (dx, dy) = (dx / length, dy / length);
    let at = |p: Point, along: f32, across: f32| {
        Point::new(
            p.x + dx * along - dy * across,
            p.y + dy * along + dx * across,
        )
    };
    match cap {
        LineCap::Butt => vec![at(a, 0., -r), at(b, 0., -r), at(b, 0., r), at(a, 0., r)],
        LineCap::Square => vec![at(a, -r, -r), at(b, r, -r), at(b, r, r), at(a, -r, r)],
        LineCap::Round => {
            let half = |p: Point, from: f32| {
                (0..=64).map(move |i| {
                    let (s, c) = (from + std::f32::consts::PI * i as f32 / 64.).sin_cos();
                    at(p, c * r, s * r)
                })
            };
            let turn = std::f32::consts::FRAC_PI_2;
            half(b, -turn).chain(half(a, turn)).collect()
        }
    }
}

#[test]
fn short_lines_cover_exactly_their_area() {
    const SCALE: f32 = 2.;
    let ink = Color::rgba(255, 255, 255, 160);
    let lines = [
        ((4., 5.), (13., 5.)),
        ((4., 5.25), (13., 5.25)),
        ((7., 3.), (7., 12.)),
        ((7.3, 3.6), (7.3, 12.6)),
        ((3., 3.), (10., 10.)),
        ((3.2, 9.7), (11.9, 4.1)),
        ((5.1, 5.1), (5.9, 5.4)),
    ];
    let turned = Transform2D::rotate(0.3)
        .then(Transform2D::scale(1.3, 1.3))
        .then(Transform2D::translate(5., -1.));
    let clip = Rect::new(5.25, 4.5, 6., 5.);
    for cap in [LineCap::Butt, LineCap::Round, LineCap::Square] {
        for width in [0.4, 1., 1.5, 3., 6.] {
            for (a, b) in lines {
                for (map, clipped) in [
                    (Transform2D::IDENTITY, false),
                    (Transform2D::IDENTITY, true),
                    (turned, false),
                    (turned, true),
                ] {
                    let (a, b) = (Point::new(a.0, a.1), Point::new(b.0, b.1));
                    let path = PathBuilder::new().move_to(a).line_to(b).build();
                    let mut stroke = Stroke::new(width, ink);
                    stroke.cap = cap;
                    let mut frame = Frame::new(Size::new(24., 24.), SCALE);
                    if clipped {
                        frame.with_clip(clip, |f| {
                            f.with_transform(map, |f| f.stroke(&path, stroke));
                        });
                    } else {
                        frame.with_transform(map, |f| f.stroke(&path, stroke));
                    }
                    let got = frame.into_geometry().rasterize(SCALE);
                    let shape: Vec<[f64; 2]> = pen(a, b, width, cap)
                        .into_iter()
                        .map(|p| {
                            let p = map.transform_point(p);
                            [f64::from(p.x * SCALE), f64::from(p.y * SCALE)]
                        })
                        .collect();
                    // A round end is flattened into chords within 0.08 of a pixel.
                    let slack = if cap == LineCap::Round {
                        (0.1 * f32::from(ink.a)) as u8
                    } else {
                        1
                    };
                    for y in 0..got.height() {
                        for x in 0..got.width() {
                            let (l, t) = (f64::from(x), f64::from(y));
                            let mut part = keep(&shape, |p| p[0] - l);
                            part = keep(&part, |p| l + 1. - p[0]);
                            part = keep(&part, |p| p[1] - t);
                            part = keep(&part, |p| t + 1. - p[1]);
                            if clipped {
                                let s = f64::from(SCALE);
                                part = keep(&part, |p| p[0] - f64::from(clip.x) * s);
                                part = keep(&part, |p| f64::from(clip.right()) * s - p[0]);
                                part = keep(&part, |p| p[1] - f64::from(clip.y) * s);
                                part = keep(&part, |p| f64::from(clip.bottom()) * s - p[1]);
                            }
                            let want = (area(&part) * f64::from(ink.a)).round() as u8;
                            let alpha = alpha(&got, x, y);
                            assert!(
                                alpha.abs_diff(want) <= slack,
                                "{cap:?} w{width} {a:?}-{b:?} clipped {clipped} \
                                 turned {}: {x},{y} is {alpha}, not {want}",
                                map != Transform2D::IDENTITY
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn lines_that_cross_and_meet_in_one_path_are_painted_once() {
    let ink = Color::rgba(255, 255, 255, 100);
    let path = PathBuilder::new()
        .move_to(Point::new(4., 10.))
        .line_to(Point::new(16., 10.))
        .move_to(Point::new(10., 4.))
        .line_to(Point::new(10., 16.))
        .line_to(Point::new(16., 10.))
        .build();
    for cap in [LineCap::Butt, LineCap::Round, LineCap::Square] {
        let mut stroke = Stroke::new(3., ink);
        stroke.cap = cap;
        let mut frame = Frame::new(Size::new(20., 20.), 2.);
        frame.stroke(&path, stroke);
        let got = frame.into_geometry().rasterize(2.);
        assert_eq!(alpha(&got, 20, 20), ink.a, "{cap:?}: the crossing");
        for y in 0..40 {
            for x in 0..40 {
                assert!(alpha(&got, x, y) <= ink.a, "{cap:?}: {x},{y}");
            }
        }
    }
}

#[test]
fn a_single_line_covers_what_the_same_line_in_two_pieces_does() {
    // A line with flat ends takes a shortcut; with a point halfway it is outlined in full.
    // Quarters keep that point exact.
    let lines = [
        ((4., 5.), (13., 5.)),
        ((7.25, 3.5), (7.25, 12.5)),
        ((3., 3.), (10., 10.)),
        ((3.25, 9.75), (12.25, 4.25)),
    ];
    let turned = Transform2D::rotate(0.3).then(Transform2D::translate(5., -1.));
    for cap in [LineCap::Butt, LineCap::Square] {
        for width in [0.5, 1., 3., 6.] {
            for (a, b) in lines {
                for map in [Transform2D::IDENTITY, turned] {
                    let (a, b) = (Point::new(a.0, a.1), Point::new(b.0, b.1));
                    let halfway = Point::new((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
                    let mut stroke = Stroke::new(width, Color::rgba(255, 255, 255, 160));
                    stroke.cap = cap;
                    let draw = |path: &Path| {
                        let mut frame = Frame::new(Size::new(24., 24.), 2.);
                        frame.with_clip(Rect::new(2., 2., 17.5, 17.5), |f| {
                            f.with_transform(map, |f| f.stroke(path, stroke));
                        });
                        frame.into_geometry().rasterize(2.)
                    };
                    let one = draw(&PathBuilder::new().move_to(a).line_to(b).build());
                    let mut two = PathBuilder::new();
                    two.move_to(a).line_to(halfway).line_to(b);
                    let two = draw(&two.build());
                    for (i, (x, y)) in one.rgba().iter().zip(two.rgba()).enumerate() {
                        assert!(x.abs_diff(*y) <= 1, "{cap:?} w{width} {a:?}-{b:?}: {i}");
                    }
                }
            }
        }
    }
}
