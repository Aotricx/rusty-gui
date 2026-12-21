//! SVG subset: XML tolerance, path grammar, transforms, pixels, widget probes and fuzzing.
#![allow(clippy::unwrap_used)]
use rusty_gui::graphics::{Frame, PathCommand, Transform2D};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::svg::{
    AspectRatio, SvgDocument, SvgError,
    data::{parse_length, parse_transform},
    parse_color, parse_path_data, parse_xml,
};
use rusty_gui::widgets::svg::{Svg, SvgTint};
use rusty_gui::{Color, Point, Rect, Size, Theme};
use std::sync::Arc;

const RED: Color = Color::rgb(255, 0, 0);

/// Rasterizes at scale 1 into physical pixels (RGBA).
fn render(src: &str, w: f32, h: f32, tint: Color) -> (Vec<u8>, u32) {
    let doc = SvgDocument::parse(src).unwrap();
    let mut frame = Frame::new(Size::new(w, h), 1.);
    doc.draw(&mut frame, Rect::new(0., 0., w, h), tint);
    let image = frame.into_geometry().image();
    (image.rgba().to_vec(), image.width())
}
fn px(img: &(Vec<u8>, u32), x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.1 + x) * 4) as usize;
    [img.0[i], img.0[i + 1], img.0[i + 2], img.0[i + 3]]
}
fn near(a: [u8; 4], b: [u8; 4], tol: i32) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| (i32::from(*x) - i32::from(y)).abs() <= tol)
}

// ---- XML ----

#[test]
fn xml_tolerance() {
    let src = "<?xml version='1.0'?><!DOCTYPE svg [<!ENTITY a 'b'>]><!-- c --><svg:svg xmlns:svg='x' a=\"1 &amp; 2 &#65;&#x42;\" b='q'><![CDATA[<g>]]><g/><path d=M0,0 /></svg:svg>";
    let n = parse_xml(src).unwrap();
    assert_eq!(n.name, "svg");
    assert_eq!(n.attr("a"), Some("1 & 2 AB"));
    assert_eq!(n.children.len(), 2);
    assert_eq!(n.children[1].attr("d"), Some("M0,0"));
    // Unterminated and mismatched input still yields a tree.
    let n = parse_xml("<svg><g><path d='M0 0'></svg>").unwrap();
    assert_eq!(n.children[0].children[0].name, "path");
    assert!(parse_xml("").is_none());
    assert!(parse_xml("just text").is_none());
    assert!(parse_xml("<svg><g a='unterminated").is_some());
    assert_eq!(SvgDocument::parse("").unwrap_err(), SvgError::Empty);
    assert!(matches!(
        SvgDocument::parse("<html/>"),
        Err(SvgError::NotSvg(_))
    ));
    let deep = "<g>".repeat(5000);
    assert!(parse_xml(&format!("<svg>{deep}")).is_some());
}

// ---- path grammar ----

fn pts(src: &str) -> Vec<PathCommand> {
    parse_path_data(src).commands().to_vec()
}
fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

#[test]
fn path_grammar_golden() {
    use PathCommand::*;
    assert_eq!(
        pts("M10 10 h5 v5 H0 V0 z"),
        [
            MoveTo(p(10., 10.)),
            LineTo(p(15., 10.)),
            LineTo(p(15., 15.)),
            LineTo(p(0., 15.)),
            LineTo(p(0., 0.)),
            Close
        ]
    );
    // Implicit repeats: M becomes L, relative stays relative.
    assert_eq!(
        pts("m1 1 2 0 0 3"),
        [MoveTo(p(1., 1.)), LineTo(p(3., 1.)), LineTo(p(3., 4.))]
    );
    // Packed numbers and exponents.
    assert_eq!(
        pts("M1.5.5-2e1-3"),
        [MoveTo(p(1.5, 0.5)), LineTo(p(-20., -3.))]
    );
    // Smooth cubic reflects the previous control point.
    assert_eq!(
        pts("M0 0 C0 10 10 10 10 0 S20 -10 20 0"),
        [
            MoveTo(p(0., 0.)),
            CubicTo(p(0., 10.), p(10., 10.), p(10., 0.)),
            CubicTo(p(10., -10.), p(20., -10.), p(20., 0.)),
        ]
    );
    // Smooth quad reflects; T after a non-quad uses the current point.
    assert_eq!(
        pts("M0 0 Q5 5 10 0 T20 0 t10 0"),
        [
            MoveTo(p(0., 0.)),
            QuadTo(p(5., 5.), p(10., 0.)),
            QuadTo(p(15., -5.), p(20., 0.)),
            QuadTo(p(25., 5.), p(30., 0.)),
        ]
    );
    // Relative curves.
    assert_eq!(
        pts("M5 5 c1 2 3 4 5 6"),
        [
            MoveTo(p(5., 5.)),
            CubicTo(p(6., 7.), p(8., 9.), p(10., 11.))
        ]
    );
    // Errors keep what parsed; garbage yields nothing.
    assert_eq!(pts("M1 1 L2 2 L3"), [MoveTo(p(1., 1.)), LineTo(p(2., 2.))]);
    assert!(pts("L1 1").is_empty());
    assert!(pts("").is_empty());
    assert!(pts("#$%").is_empty());
    // Close then draw continues from the subpath start.
    let c = pts("M2 2 L4 2 z l1 1");
    assert_eq!(c.last(), Some(&LineTo(p(3., 3.))));
}

#[test]
fn arcs_become_cubics_that_stay_on_the_ellipse() {
    // Half circle of radius 5 from (0,0) to (10,0), sweeping clockwise (through y<0).
    let cmds = pts("M0 0 A5 5 0 0 1 10 0");
    let mut last = p(0., 0.);
    let mut max_dev = 0f32;
    for c in &cmds[1..] {
        let PathCommand::CubicTo(a, b, e) = *c else {
            panic!("expected cubic")
        };
        for t in [0.25f32, 0.5, 0.75] {
            let u = 1. - t;
            let x =
                u * u * u * last.x + 3. * u * u * t * a.x + 3. * u * t * t * b.x + t * t * t * e.x;
            let y =
                u * u * u * last.y + 3. * u * u * t * a.y + 3. * u * t * t * b.y + t * t * t * e.y;
            max_dev = max_dev.max(((x - 5.).hypot(y) - 5.).abs());
        }
        last = e;
    }
    assert!(max_dev < 0.02, "deviation {max_dev}");
    assert_eq!(last, p(10., 0.));
    // Sweep flag selects the side.
    let PathCommand::CubicTo(a, ..) = pts("M0 0 A5 5 0 0 1 10 0")[1] else {
        panic!()
    };
    let PathCommand::CubicTo(b, ..) = pts("M0 0 A5 5 0 0 0 10 0")[1] else {
        panic!()
    };
    assert!(
        a.y < 0. && b.y > 0.,
        "sweep=1 is clockwise on a y-down screen"
    );
    // Compact flags and too-small radii scale up; zero radius is a line.
    assert_eq!(pts("M0 0a5 5 0 0010 0").len(), 3);
    assert_eq!(
        pts("M0 0A0 5 0 0 1 10 0")[1],
        PathCommand::LineTo(p(10., 0.))
    );
    assert!(matches!(
        pts("M0 0A1 1 0 0 1 10 0")[1],
        PathCommand::CubicTo(..)
    ));
    // Large arc flag: three quarters of a circle needs three or more segments.
    assert!(pts("M5 0 A5 5 0 1 1 0 5").len() >= 4);
}

// ---- transforms ----

fn apply(t: Transform2D, x: f32, y: f32) -> (f32, f32) {
    let q = t.transform_point(p(x, y));
    (q.x, q.y)
}
fn close(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4
}

#[test]
fn transform_math() {
    let t = parse_transform("translate(10 20) scale(2)").unwrap();
    assert!(
        close(apply(t, 1., 1.), (12., 22.)),
        "scale first, then translate"
    );
    assert!(close(
        apply(parse_transform("translate(5)").unwrap(), 0., 0.),
        (5., 0.)
    ));
    assert!(close(
        apply(parse_transform("scale(2 3)").unwrap(), 1., 1.),
        (2., 3.)
    ));
    assert!(close(
        apply(parse_transform("rotate(90)").unwrap(), 1., 0.),
        (0., 1.)
    ));
    assert!(close(
        apply(parse_transform("rotate(180 5 5)").unwrap(), 6., 5.),
        (4., 5.)
    ));
    assert!(close(
        apply(parse_transform("skewX(45)").unwrap(), 0., 2.),
        (2., 2.)
    ));
    assert!(close(
        apply(parse_transform("skewY(45)").unwrap(), 3., 0.),
        (3., 3.)
    ));
    assert!(close(
        apply(parse_transform("matrix(1 0 0 1 7 8)").unwrap(), 0., 0.),
        (7., 8.)
    ));
    assert!(close(
        apply(
            parse_transform("rotate(90),translate(1,0)").unwrap(),
            0.,
            0.
        ),
        (0., 1.)
    ));
    assert_eq!(parse_transform("").unwrap(), Transform2D::IDENTITY);
    for bad in ["scale(", "foo(1)", "matrix(1 2)", "translate(a)", ")("] {
        assert!(parse_transform(bad).is_none(), "{bad}");
    }
    assert_eq!(parse_length("1in", 0.), Some(96.));
    assert_eq!(parse_length("50%", 200.), Some(100.));
    assert_eq!(parse_length("3furlong", 0.), None);
}

#[test]
fn colors() {
    assert_eq!(parse_color("#f00"), Some(RED));
    assert_eq!(parse_color("#ff000080"), Some(Color::rgba(255, 0, 0, 128)));
    assert_eq!(parse_color("rgb(255, 0, 0)"), Some(RED));
    assert_eq!(
        parse_color("rgba(0,0,255,0.5)"),
        Some(Color::rgba(0, 0, 255, 128))
    );
    assert_eq!(parse_color("RED"), Some(RED));
    assert_eq!(parse_color("transparent"), Some(Color::TRANSPARENT));
    for bad in ["#12", "#ggg", "rgb(1,2)", "nonsense", ""] {
        assert_eq!(parse_color(bad), None, "{bad}");
    }
}

// ---- document model ----

#[test]
fn sizes_and_view_box() {
    let d = SvgDocument::parse("<svg viewBox='0 0 24 12'/>").unwrap();
    assert_eq!(d.size(), Size::new(24., 12.));
    let d = SvgDocument::parse("<svg width='48' viewBox='0 0 24 12'/>").unwrap();
    assert_eq!(d.size(), Size::new(48., 24.));
    let d = SvgDocument::parse("<svg width='10' height='20'/>").unwrap();
    assert_eq!(d.view_box(), Rect::new(0., 0., 10., 20.));
    let d = SvgDocument::parse("<svg/>").unwrap();
    assert_eq!(d.size(), Size::new(24., 24.));
    assert!(!d.warnings().is_empty());
    assert_eq!(AspectRatio::parse("none").align, None);
    assert!(AspectRatio::parse("xMinYMax slice").slice);
}

#[test]
fn unsupported_content_is_recorded_not_fatal() {
    let d = SvgDocument::parse(
        "<svg viewBox='0 0 10 10'><defs><linearGradient id='g'/></defs>\
         <rect width='10' height='10' fill='url(#g)'/><text>hi</text><filter/>\
         <circle cx='5' cy='5' r='2' stroke-dasharray='1 2'/></svg>",
    )
    .unwrap();
    let w = d.warnings().join("|");
    assert!(w.contains("paint server"), "{w}");
    assert!(w.contains("<text>") && w.contains("<filter>"), "{w}");
    assert!(w.contains("dasharray"), "{w}");
    assert_eq!(d.shapes().len(), 2);
}

// ---- pixels ----

#[test]
fn rect_fill_and_style_precedence() {
    let img = render(
        "<svg viewBox='0 0 20 20'><rect x='5' y='5' width='10' height='10' fill='blue' style='fill:#ff0000'/></svg>",
        20.,
        20.,
        Color::WHITE,
    );
    assert_eq!(px(&img, 10, 10), [255, 0, 0, 255]);
    assert_eq!(px(&img, 2, 2)[3], 0);
    assert_eq!(px(&img, 5, 5), [255, 0, 0, 255]);
    assert_eq!(px(&img, 4, 5)[3], 0);
    assert_eq!(px(&img, 14, 14), [255, 0, 0, 255]);
    assert_eq!(px(&img, 15, 15)[3], 0);
}

#[test]
fn circle_area_matches_analytic_expectation() {
    let img = render(
        "<svg viewBox='0 0 40 40'><circle cx='20' cy='20' r='15'/></svg>",
        40.,
        40.,
        Color::WHITE,
    );
    let area: f32 = (0..40u32)
        .flat_map(|y| (0..40u32).map(move |x| (x, y)))
        .map(|(x, y)| f32::from(px(&img, x, y)[3]) / 255.)
        .sum();
    let expected = std::f32::consts::PI * 225.;
    assert!(
        (area - expected).abs() / expected < 0.01,
        "{area} vs {expected}"
    );
    assert_eq!(px(&img, 20, 20), [0, 0, 0, 255]);
    assert_eq!(px(&img, 1, 1)[3], 0);
    // Ellipse and rounded rect corner.
    let e = render(
        "<svg viewBox='0 0 40 20'><ellipse cx='20' cy='10' rx='18' ry='8' fill='red'/></svg>",
        40.,
        20.,
        Color::WHITE,
    );
    assert_eq!(px(&e, 20, 10), [255, 0, 0, 255]);
    assert_eq!(px(&e, 3, 3)[3], 0);
    let r = render(
        "<svg viewBox='0 0 20 20'><rect width='20' height='20' rx='8' fill='red'/></svg>",
        20.,
        20.,
        Color::WHITE,
    );
    assert_eq!(px(&r, 0, 0)[3], 0, "rounded corner is empty");
    assert_eq!(px(&r, 10, 10), [255, 0, 0, 255]);
    assert_eq!(px(&r, 10, 0)[3], 255);
}

#[test]
fn strokes_caps_and_joins() {
    let img = render(
        "<svg viewBox='0 0 20 20'><line x1='4' y1='10' x2='16' y2='10' stroke='red' stroke-width='4'/></svg>",
        20.,
        20.,
        Color::WHITE,
    );
    assert_eq!(px(&img, 10, 9), [255, 0, 0, 255]);
    assert_eq!(px(&img, 10, 11), [255, 0, 0, 255]);
    assert_eq!(px(&img, 10, 7)[3], 0);
    assert_eq!(px(&img, 2, 10)[3], 0, "butt cap does not extend");
    let sq = render(
        "<svg viewBox='0 0 20 20'><line x1='4' y1='10' x2='16' y2='10' stroke='red' stroke-width='4' stroke-linecap='square'/></svg>",
        20.,
        20.,
        Color::WHITE,
    );
    assert_eq!(px(&sq, 2, 10), [255, 0, 0, 255]);
    // Lines have no interior: fill defaults to black but a line encloses no area.
    assert_eq!(px(&img, 10, 5)[3], 0);
    // Stroke-only closed polygon leaves the center clear with fill none.
    let poly = render(
        "<svg viewBox='0 0 20 20'><polygon points='2,2 18,2 18,18 2,18' fill='none' stroke='red' stroke-width='2' stroke-linejoin='round'/></svg>",
        20.,
        20.,
        Color::WHITE,
    );
    assert_eq!(px(&poly, 10, 10)[3], 0);
    assert_eq!(px(&poly, 2, 10), [255, 0, 0, 255]);
}

#[test]
fn current_color_opacity_and_rules() {
    let tint = Color::rgb(10, 200, 30);
    let img = render(
        "<svg viewBox='0 0 20 20'><rect width='20' height='20' fill='currentColor'/></svg>",
        20.,
        20.,
        tint,
    );
    assert_eq!(px(&img, 10, 10), [10, 200, 30, 255]);
    let half = render(
        "<svg viewBox='0 0 20 20' fill='red' opacity='0.5'><g opacity='0.5'><rect width='20' height='20'/></g></svg>",
        20.,
        20.,
        tint,
    );
    assert!(
        near(px(&half, 10, 10), [255, 0, 0, 64], 2),
        "{:?}",
        px(&half, 10, 10)
    );
    let fo = render(
        "<svg viewBox='0 0 4 4'><rect width='4' height='4' fill='red' fill-opacity='0.5'/></svg>",
        4.,
        4.,
        tint,
    );
    assert!(near(px(&fo, 1, 1), [255, 0, 0, 128], 2));
    // Nested squares: evenodd leaves a hole, nonzero does not.
    let d = "M0 0H20V20H0zM5 5H15V15H5z";
    let eo = render(
        &format!("<svg viewBox='0 0 20 20'><path d='{d}' fill='red' fill-rule='evenodd'/></svg>"),
        20.,
        20.,
        tint,
    );
    assert_eq!(px(&eo, 10, 10)[3], 0);
    assert_eq!(px(&eo, 2, 2), [255, 0, 0, 255]);
    let nz = render(
        &format!("<svg viewBox='0 0 20 20'><path d='{d}' fill='red'/></svg>"),
        20.,
        20.,
        tint,
    );
    assert_eq!(px(&nz, 10, 10), [255, 0, 0, 255]);
}

#[test]
fn transforms_use_and_aspect_ratio() {
    let img = render(
        "<svg viewBox='0 0 20 20'><g transform='translate(10 0)'><rect width='10' height='10' fill='red' transform='scale(1 2)'/></g></svg>",
        20.,
        20.,
        Color::WHITE,
    );
    assert_eq!(px(&img, 15, 15), [255, 0, 0, 255]);
    assert_eq!(px(&img, 5, 5)[3], 0);
    let used = render(
        "<svg viewBox='0 0 20 20'><defs><rect id='r' width='4' height='4' fill='red'/></defs><use href='#r' x='10' y='10'/><use xlink:href='#r' x='2'/></svg>",
        20.,
        20.,
        Color::WHITE,
    );
    assert_eq!(px(&used, 11, 11), [255, 0, 0, 255]);
    assert_eq!(px(&used, 3, 1), [255, 0, 0, 255]);
    assert_eq!(px(&used, 8, 8)[3], 0);
    // A self-referencing use terminates.
    let cyc = SvgDocument::parse(
        "<svg viewBox='0 0 4 4'><g id='a'><use href='#a'/><rect width='1' height='1'/></g></svg>",
    )
    .unwrap();
    assert!(!cyc.warnings().is_empty());
    // Meet centers a square drawing in a wide frame; slice covers it.
    let wide = render(
        "<svg viewBox='0 0 10 10'><rect width='10' height='10' fill='red'/></svg>",
        40.,
        10.,
        Color::WHITE,
    );
    assert_eq!(px(&wide, 20, 5), [255, 0, 0, 255]);
    assert_eq!(px(&wide, 5, 5)[3], 0);
    let slice = render(
        "<svg viewBox='0 0 10 10' preserveAspectRatio='xMidYMid slice'><rect width='10' height='10' fill='red'/></svg>",
        40.,
        10.,
        Color::WHITE,
    );
    assert_eq!(px(&slice, 5, 5), [255, 0, 0, 255]);
    let stretch = render(
        "<svg viewBox='0 0 10 10' preserveAspectRatio='none'><rect width='10' height='10' fill='red'/></svg>",
        40.,
        10.,
        Color::WHITE,
    );
    assert_eq!(px(&stretch, 39, 9), [255, 0, 0, 255]);
    let min = render(
        "<svg viewBox='0 0 10 10' preserveAspectRatio='xMinYMin'><rect width='10' height='10' fill='red'/></svg>",
        40.,
        10.,
        Color::WHITE,
    );
    assert_eq!(px(&min, 5, 5), [255, 0, 0, 255]);
    assert_eq!(px(&min, 20, 5)[3], 0);
}

#[test]
fn drawing_is_clipped_to_bounds() {
    let img = render(
        "<svg viewBox='0 0 10 10'><rect x='-50' y='-50' width='200' height='200' fill='red'/></svg>",
        10.,
        10.,
        Color::WHITE,
    );
    assert_eq!(px(&img, 0, 0), [255, 0, 0, 255]);
    assert_eq!(px(&img, 9, 9), [255, 0, 0, 255]);
}

// ---- widget ----

const ICON: &str = "<svg viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2' stroke-linecap='round' stroke-linejoin='round'><circle cx='12' cy='12' r='9'/><path d='M12 7v5l3 3'/></svg>";

#[test]
fn widget_probes_in_all_configurations() {
    let doc = Arc::new(SvgDocument::parse(ICON).unwrap());
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for tint in [SvgTint::Text, SvgTint::Muted, SvgTint::Accent] {
                let w = Svg::new(doc.clone(), "Clock")
                    .with_tint(tint)
                    .with_size(Size::new(48., 48.));
                let mut host = HeadlessHost::new(w, theme.clone(), 160, 120, 2., compact);
                assert_eq!(host.audit(), vec![], "{tint:?} compact={compact}");
                let pix = host.render();
                assert!(
                    pix.data
                        .chunks_exact(4)
                        .any(|c| c[..3] == tint_rgb(tint, &theme)),
                    "tint pixels present"
                );
            }
            let d = Svg::decorative(doc.clone());
            let mut host = HeadlessHost::new(d, theme.clone(), 160, 120, 1., compact);
            assert_eq!(host.audit(), vec![]);
        }
    }
}
fn tint_rgb(tint: SvgTint, theme: &Theme) -> [u8; 3] {
    let c = tint.color(theme);
    [c.r, c.g, c.b]
}

#[test]
fn widget_accessibility_and_cache() {
    let doc = Arc::new(SvgDocument::parse(ICON).unwrap());
    assert_eq!(Svg::new(doc.clone(), "Clock").alt(), Some("Clock"));
    assert_eq!(Svg::decorative(doc.clone()).alt(), None);
    let mut host = HeadlessHost::new(
        Svg::new(doc, "Clock"),
        Theme::default_dark(),
        160,
        120,
        2.,
        false,
    );
    host.render();
    host.render();
    // Second paint of unchanged size, scale and tint reuses the raster.
    let cache = host.widget.cache();
    assert_eq!((cache.hits(), cache.misses()), (1, 1));
}

// ---- fuzz ----

struct Xorshift(u64);
impl Xorshift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

#[test]
fn malformed_input_never_panics() {
    let corpus = [
        ICON,
        "<svg viewBox='0 0 10 10'><path d='M1 1 L9 9 A3 3 0 1 1 2 2 Q1 2 3 4 T5 5 S1 1 2 2 C1 2 3 4 5 6z'/><g transform='rotate(45 5 5)'><rect width='5' height='5' rx='1'/></g></svg>",
        "<svg><use href='#a'/><g id='a'><use href='#a'/></g><polyline points='1 2 3'/></svg>",
    ];
    let mut rng = Xorshift(0x9E37_79B9_7F4A_7C15);
    let alphabet = b"<>/=\"' &;#-.,0123456789eEMmLlHhVvCcSsQqTtAaZzxyd()\n\xff";
    for round in 0..4000 {
        let mut bytes = corpus[round % corpus.len()].as_bytes().to_vec();
        for _ in 0..1 + rng.below(8) {
            let at = rng.below(bytes.len() + 1);
            match rng.below(4) {
                0 if at < bytes.len() => bytes[at] = alphabet[rng.below(alphabet.len())],
                1 => bytes.insert(at, alphabet[rng.below(alphabet.len())]),
                2 if at < bytes.len() => {
                    bytes.remove(at);
                }
                _ => bytes.truncate(at),
            }
        }
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let _ = parse_xml(&text);
        let _ = parse_path_data(&text);
        let _ = parse_transform(&text);
        let _ = parse_color(&text);
        let _ = parse_length(&text, 10.);
        if let Ok(doc) = SvgDocument::parse(&text) {
            if round % 16 == 0 {
                let mut frame = Frame::new(Size::new(16., 16.), 1.);
                doc.draw(&mut frame, Rect::new(0., 0., 16., 16.), Color::WHITE);
                let _ = frame.into_geometry();
            }
        }
    }
    // Pure noise.
    for _ in 0..500 {
        let len = rng.below(64);
        let noise: Vec<u8> = (0..len).map(|_| (rng.next() & 0xff) as u8).collect();
        let text = String::from_utf8_lossy(&noise).into_owned();
        let _ = SvgDocument::parse(&text);
        let _ = parse_path_data(&text);
    }
    // Pathological numbers.
    for d in [
        "M1e999 1e999L-1e999 0",
        "M0 0 A1e30 1e-30 360 1 1 1e30 1e30",
        "M nan nan",
        "M0 0 L1e38 1e38 L-1e38 1e38z",
    ] {
        let doc = format!("<svg viewBox='0 0 10 10'><path d='{d}' stroke='red'/></svg>");
        let doc = SvgDocument::parse(&doc).unwrap();
        let mut frame = Frame::new(Size::new(10., 10.), 1.);
        doc.draw(&mut frame, Rect::new(0., 0., 10., 10.), Color::WHITE);
        let _ = frame.into_geometry();
    }
}

// ---- hostile input ----

#[test]
fn use_bombs_are_cut_off() {
    let cycle = format!(
        "<svg viewBox='0 0 4 4'><g id='a'>{}</g></svg>",
        "<use href='#a'/>".repeat(10)
    );
    let d = SvgDocument::parse(&cycle).unwrap();
    assert!(!d.warnings().is_empty());
    // No cycle at all: sixteen levels of groups holding only `use`, ten each.
    let mut fan = String::from("<svg viewBox='0 0 4 4'><defs><g id='g16'/>");
    for level in (0..16).rev() {
        let uses = format!("<use href='#g{}'/>", level + 1).repeat(10);
        fan.push_str(&format!("<g id='g{level}'>{uses}</g>"));
    }
    fan.push_str("</defs><use href='#g0'/></svg>");
    let d = SvgDocument::parse(&fan).unwrap();
    assert!(d.warnings().iter().any(|w| w.contains("too complex")));
}

#[test]
fn repeated_large_paths_share_one_command_budget() {
    let path = format!("M0 0{}", " L1 1".repeat(2_000));
    let uses = "<use href='#p'/>".repeat(2_000);
    let src = format!("<svg viewBox='0 0 4 4'><defs><path id='p' d='{path}'/></defs>{uses}</svg>");
    let d = SvgDocument::parse(&src).unwrap();
    let total: usize = d.shapes().iter().map(|s| s.path.commands().len()).sum();
    assert!(total <= 1_000_000, "{total}");
    assert!(d.warnings().iter().any(|w| w.contains("path data")));
}

#[test]
fn non_finite_lengths_are_refused_instead_of_panicking() {
    assert_eq!(parse_length("3e38in", 10.), None);
    assert_eq!(parse_length("500%", 3e38), None);
    let d = SvgDocument::parse(
        "<svg width='3e38in' height='10'><rect width='0%' height='1' rx='1'/></svg>",
    )
    .unwrap();
    assert!(d.size().width.is_finite());
    let d = SvgDocument::parse("<svg width='3e38' height='10' viewBox='0 0 1e-3 10'/>").unwrap();
    assert!(d.size().width <= 100_000.);
}

#[test]
fn a_run_of_ampersands_decodes_in_linear_time() {
    let text = "&".repeat(1 << 20);
    let started = std::time::Instant::now();
    let node = parse_xml(&format!("<svg a='{text}'/>")).unwrap();
    assert_eq!(node.attr("a"), Some(text.as_str()));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn warnings_quote_only_the_start_of_a_value() {
    let long = "z".repeat(10_000);
    let d = SvgDocument::parse(&format!(
        "<svg viewBox='0 0 4 4'><rect fill='{long}' transform='{long}' width='1' height='1'/></svg>"
    ))
    .unwrap();
    assert!(!d.warnings().is_empty());
    assert!(d.warnings().iter().all(|w| w.len() < 160));
}
