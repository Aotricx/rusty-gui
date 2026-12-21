//! Vector path accuracy and analytical coverage regressions.
use rusty_gui::{Color, Pixmap, Point as P, Rect, graphics::*};

#[test]
fn transforms_apply_in_reading_order() {
    let t = Transform2D::scale(2., 3.)
        .then(Transform2D::rotate(std::f32::consts::FRAC_PI_2))
        .then(Transform2D::translate(10., 20.));
    let p = t.transform_point(P::new(1., 2.));
    assert!((p.x - 4.).abs() < 0.0001 && (p.y - 22.).abs() < 0.0001);
    assert_eq!(t.then(Transform2D::IDENTITY), t);
}

#[test]
fn adaptive_curves_stay_within_tolerance() {
    let mut b = PathBuilder::new();
    let path = b
        .move_to(P::ZERO)
        .quad_to(P::new(50., 100.), P::new(100., 0.))
        .move_to(P::ZERO)
        .cubic_to(P::new(0., 100.), P::new(100., -100.), P::new(100., 0.))
        .build();
    let fine = path.flatten(0.1);
    let coarse = path.flatten(1.);
    assert_eq!(fine.len(), 2);
    for (i, line) in fine.iter().enumerate() {
        assert!(line.points.len() > coarse[i].points.len());
        for k in 0..=1000 {
            let t = k as f32 / 1000.;
            let u = 1. - t;
            let p = if i == 0 {
                P::new(100. * t, 200. * u * t)
            } else {
                P::new(100. * t * t * (3. - 2. * t), 300. * u * t * (u - t))
            };
            assert!(line.points.windows(2).any(|w| {
                let (a, b) = (w[0], w[1]);
                let (x, y) = (b.x - a.x, b.y - a.y);
                let s = (((p.x - a.x) * x + (p.y - a.y) * y) / (x * x + y * y)).clamp(0., 1.);
                (a.x + s * x - p.x).hypot(a.y + s * y - p.y) <= 0.101
            }));
        }
    }
}

fn filled(path: &Path, rule: FillRule) -> Pixmap {
    let mut pix = Pixmap::new(32, 32, 1.);
    fill_path(
        &mut pix,
        path,
        Fill {
            color: Color::WHITE,
            rule,
        },
    );
    pix
}

#[test]
fn winding_and_parity_resolve_before_antialiasing() {
    let path = PathBuilder::new()
        .rect(Rect::new(0.25, 0.25, 30., 30.))
        .rect(Rect::new(5.25, 5., 10., 10.))
        .build();
    let solid = filled(&path, FillRule::NonZero);
    let hole = filled(&path, FillRule::EvenOdd);
    assert_eq!(solid.pixel(8, 8).a, 255);
    assert_eq!(hole.pixel(8, 8).a, 0);
    assert_eq!(hole.pixel(5, 8).a, 64);
    assert_eq!(solid.pixel(5, 8).a, 255);
    assert_eq!(hole.pixel(0, 0).a, 143);
    let reversed = PathBuilder::new()
        .rect(Rect::new(0., 0., 20., 20.))
        .move_to(P::new(5., 5.))
        .line_to(P::new(5., 15.))
        .line_to(P::new(15., 15.))
        .line_to(P::new(15., 5.))
        .close()
        .build();
    assert_eq!(filled(&reversed, FillRule::NonZero).pixel(8, 8).a, 0);
}

#[test]
fn crossing_inside_one_pixel_and_thin_sliver_have_exact_area() {
    let path = PathBuilder::new()
        .move_to(P::ZERO)
        .line_to(P::new(1., 1.))
        .line_to(P::new(0., 1.))
        .line_to(P::new(1., 0.))
        .close()
        .rect(Rect::new(3., 1.01, 1., 0.02))
        .build();
    for rule in [FillRule::EvenOdd, FillRule::NonZero] {
        let pix = filled(&path, rule);
        assert_eq!(pix.pixel(0, 0).a, 128);
        assert_eq!(pix.pixel(3, 1).a, 5);
    }
}

#[test]
fn caps_joins_and_overlaps_are_distinct() {
    let path = PathBuilder::new()
        .move_to(P::new(10., 20.))
        .line_to(P::new(24., 20.))
        .line_to(P::new(24., 6.))
        .build();
    let draw = |cap, join| {
        let mut pix = Pixmap::new(32, 32, 1.);
        stroke_path(
            &mut pix,
            &path,
            Stroke {
                width: 10.,
                color: Color::WHITE.with_alpha(0.5),
                cap,
                join,
            },
        );
        pix
    };
    let flat = draw(LineCap::Butt, LineJoin::Bevel);
    let round = draw(LineCap::Round, LineJoin::Round);
    let square = draw(LineCap::Square, LineJoin::Miter);
    assert_eq!(flat.pixel(6, 20).a, 0);
    assert_eq!(round.pixel(6, 20).a, 128);
    assert_eq!(round.pixel(5, 15).a, 0);
    assert_eq!(square.pixel(5, 15).a, 128);
    assert_eq!(flat.pixel(27, 23).a, 0);
    assert!(round.pixel(27, 23).a > 0);
    assert_eq!(round.pixel(28, 24).a, 0);
    assert_eq!(square.pixel(28, 24).a, 128);
    assert_eq!(square.pixel(21, 18).a, 128);
}

#[test]
fn zero_length_pen_mark_honors_caps() {
    let path = PathBuilder::new()
        .move_to(P::new(10., 10.))
        .line_to(P::new(10., 10.))
        .build();
    for cap in [LineCap::Butt, LineCap::Square, LineCap::Round] {
        let mut pix = Pixmap::new(20, 20, 1.);
        stroke_path(
            &mut pix,
            &path,
            Stroke {
                cap,
                ..Stroke::new(8., Color::WHITE)
            },
        );
        assert_eq!(
            pix.pixel(10, 10).a,
            if cap == LineCap::Butt { 0 } else { 255 }
        );
        assert_eq!(
            pix.pixel(6, 6).a,
            if cap == LineCap::Square { 255 } else { 0 }
        );
    }
}

#[test]
fn huge_curves_share_one_point_budget() {
    let mut builder = rusty_gui::graphics::PathBuilder::new();
    let far = 1e15;
    for _ in 0..100 {
        builder.move_to(rusty_gui::Point::ZERO).cubic_to(
            rusty_gui::Point::new(0., far),
            rusty_gui::Point::new(far, far),
            rusty_gui::Point::new(far, 0.),
        );
    }
    let path = builder.build();
    let points: usize = path.flatten(0.1).iter().map(|l| l.points.len()).sum();
    assert!(points <= (1 << 20) + 2 * path.commands().len(), "{points}");
}
