//! Seamless box-drawing and block-element glyphs, drawn as rectangles so adjacent cells
//! join without the gaps a font's side bearings leave.
use crate::{Canvas, Color, Point, Rect};

/// Arms `[left, right, up, down]` for U+2500..=U+257F: 0 none, 1 light, 2 heavy, 3 double.
const BOX: [&str; 128] = [
    "1100", "2200", "0011", "0022", "1100", "2200", "0011", "0022", "1100", "2200", "0011", "0022",
    "0101", "0201", "0102", "0202", "1001", "2001", "1002", "2002", "0110", "0210", "0120", "0220",
    "1010", "2010", "1020", "2020", "0111", "0211", "0121", "0112", "0122", "0221", "0212", "0222",
    "1011", "2011", "1021", "1012", "1022", "2021", "2012", "2022", "1101", "2101", "1201", "2201",
    "1102", "2102", "1202", "2202", "1110", "2110", "1210", "2210", "1120", "2120", "1220", "2220",
    "1111", "2111", "1211", "2211", "1121", "1112", "1122", "2121", "1221", "2112", "1212", "2221",
    "2212", "2122", "1222", "2222", "1100", "2200", "0011", "0022", "3300", "0033", "0301", "0103",
    "0303", "3001", "1003", "3003", "0310", "0130", "0330", "3010", "1030", "3030", "0311", "0133",
    "0333", "3011", "1033", "3033", "3301", "1103", "3303", "3310", "1130", "3330", "3311", "1133",
    "3333", "0101", "1001", "1010", "0110", "0000", "0000", "0000", "1000", "0010", "0100", "0001",
    "2000", "0020", "0200", "0002", "1200", "0012", "2100", "0021",
];

/// Light stroke width for box lines at `font_size`, snapped to whole device pixels at `scale`.
pub fn light_stroke(font_size: f32, scale: f32) -> f32 {
    (font_size / 14. * scale).round().max(1.) / scale
}

/// Whether `c` is drawn by [`draw`].
pub fn handles(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{259f}')
}

#[allow(clippy::too_many_arguments)]
fn segments(
    neg: bool,
    pos: bool,
    same: bool,
    opp: bool,
    lo: f32,
    hi: f32,
    c: f32,
    d: f32,
) -> [Option<(f32, f32)>; 2] {
    match (neg, pos) {
        (true, true) if same => [Some((lo, c - d)), Some((c + d, hi))],
        (true, true) => [Some((lo, hi)), None],
        (true, false) => [
            Some((
                lo,
                if same {
                    c - d
                } else if opp {
                    c + d
                } else {
                    c
                },
            )),
            None,
        ],
        (false, true) => [
            Some((
                if same {
                    c + d
                } else if opp {
                    c - d
                } else {
                    c
                },
                hi,
            )),
            None,
        ],
        _ => [None, None],
    }
}

/// Draw `c` filling `r` with `ink` over `paper`. `px` is one device pixel in logical units and
/// `light` the light stroke width. Returns `false` when `c` is not a box or block glyph.
pub fn draw(
    cv: &mut Canvas<'_>,
    c: char,
    r: Rect,
    ink: Color,
    paper: Color,
    px: f32,
    light: f32,
) -> bool {
    let u = c as u32;
    if !handles(c) {
        return false;
    }
    if u >= 0x2580 {
        block(cv, u, r, ink, paper, px);
        return true;
    }
    if matches!(u, 0x2571..=0x2573) {
        let a = Point::new(r.x, r.y);
        let b = Point::new(r.right(), r.bottom());
        let c1 = Point::new(r.right(), r.y);
        let c2 = Point::new(r.x, r.bottom());
        if u != 0x2571 {
            cv.draw_line(a, b, light, ink);
        }
        if u != 0x2572 {
            cv.draw_line(c1, c2, light, ink);
        }
        return true;
    }
    let arms: Vec<u8> = BOX[(u - 0x2500) as usize]
        .bytes()
        .map(|b| b - b'0')
        .collect();
    let [l, rt, up, dn] = [arms[0], arms[1], arms[2], arms[3]];
    let snap = |v: f32| (v / px).round() * px;
    let thick = |s: u8| match s {
        2 => light * 2.,
        _ => light,
    };
    let (cx, cy) = (snap(r.center().x), snap(r.center().y));
    let gap = light;
    let stroke = |cv: &mut Canvas<'_>, horizontal: bool, lo: f32, hi: f32, at: f32, t: f32| {
        let rect = if horizontal {
            Rect::new(lo, at - t / 2., hi - lo, t)
        } else {
            Rect::new(at - t / 2., lo, t, hi - lo)
        };
        cv.fill_rect(rect, ink);
    };
    // Double axes draw two bars with joins that depend on the perpendicular arms.
    let axes = [
        (true, l, rt, up, dn, r.x, r.right(), cx, cy),
        (false, up, dn, l, rt, r.y, r.bottom(), cy, cx),
    ];
    for (horizontal, neg, pos, perp_neg, perp_pos, lo, hi, c, at) in axes {
        if neg == 3 || pos == 3 {
            for (off, same, opp) in [
                (-gap, perp_neg == 3, perp_pos == 3),
                (gap, perp_pos == 3, perp_neg == 3),
            ] {
                for (a, b) in segments(neg != 0, pos != 0, same, opp, lo, hi, c, gap)
                    .into_iter()
                    .flatten()
                {
                    let a = if a > lo { a - light / 2. } else { a };
                    let b = if b < hi { b + light / 2. } else { b };
                    stroke(cv, horizontal, a, b, at + off, light);
                }
            }
        } else {
            let half = thick(perp_neg.max(perp_pos)) / 2.;
            let pd = perp_neg == 3 || perp_pos == 3;
            if neg != 0 {
                let t = thick(neg);
                let end = if pd && pos == 0 {
                    c - gap + light / 2.
                } else {
                    c + half.max(if pos == 0 { t / 2. } else { 0. })
                };
                stroke(cv, horizontal, lo, end, at, t);
            }
            if pos != 0 {
                let t = thick(pos);
                let start = if pd && neg == 0 {
                    c + gap - light / 2.
                } else {
                    c - half.max(if neg == 0 { t / 2. } else { 0. })
                };
                stroke(cv, horizontal, start, hi, at, t);
            }
        }
    }
    true
}

fn block(cv: &mut Canvas<'_>, u: u32, r: Rect, ink: Color, paper: Color, px: f32) {
    // Splits inside a cell sit on device pixels, or two halves would each blend with the
    // paper and leave a seam. A sliver thinner than a pixel still covers one.
    let span = |lo: f32, hi: f32| {
        let (a, b) = ((lo / px).round(), (hi / px).round());
        if b > a {
            (a * px, b * px)
        } else {
            let a = (lo / px).floor();
            (a * px, (a + 1.) * px)
        }
    };
    let frac = |x: f32, y: f32, w: f32, h: f32| {
        let (x0, x1) = span(r.x + r.width * x, r.x + r.width * (x + w));
        let (y0, y1) = span(r.y + r.height * y, r.y + r.height * (y + h));
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    };
    let quad = |cv: &mut Canvas<'_>, ul: bool, ur: bool, ll: bool, lr: bool| {
        for (on, x, y) in [(ul, 0., 0.), (ur, 0.5, 0.), (ll, 0., 0.5), (lr, 0.5, 0.5)] {
            if on {
                cv.fill_rect(frac(x, y, 0.5, 0.5), ink);
            }
        }
    };
    match u {
        0x2580 => cv.fill_rect(frac(0., 0., 1., 0.5), ink),
        0x2581..=0x2588 => {
            let h = (u - 0x2580) as f32 / 8.;
            cv.fill_rect(frac(0., 1. - h, 1., h), ink);
        }
        0x2589..=0x258f => {
            let w = (0x2590 - u) as f32 / 8.;
            cv.fill_rect(frac(0., 0., w, 1.), ink);
        }
        0x2590 => cv.fill_rect(frac(0.5, 0., 0.5, 1.), ink),
        0x2591..=0x2593 => cv.fill_rect(r, paper.mix(ink, (u - 0x2590) as f32 * 0.25)),
        0x2594 => cv.fill_rect(frac(0., 0., 1., 0.125), ink),
        0x2595 => cv.fill_rect(frac(0.875, 0., 0.125, 1.), ink),
        0x2596 => quad(cv, false, false, true, false),
        0x2597 => quad(cv, false, false, false, true),
        0x2598 => quad(cv, true, false, false, false),
        0x2599 => quad(cv, true, false, true, true),
        0x259a => quad(cv, true, false, false, true),
        0x259b => quad(cv, true, true, true, false),
        0x259c => quad(cv, true, true, false, true),
        0x259d => quad(cv, false, true, false, false),
        0x259e => quad(cv, false, true, true, false),
        _ => quad(cv, false, true, true, true),
    }
}
