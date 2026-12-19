//! Source-over onto a translucent or empty destination (the foreground of a layered frame) stays
//! within one level of the exact float formula.
use rusty_gui::Color;

fn exact(s: Color, d: Color) -> [u8; 4] {
    let (sa, da) = (f32::from(s.a) / 255.0, f32::from(d.a) / 255.0);
    let out = sa + da * (1.0 - sa);
    let ch = |sc: u8, dc: u8| {
        ((f32::from(sc) * sa + f32::from(dc) * da * (1.0 - sa)) / out).round() as u8
    };
    [
        ch(s.r, d.r),
        ch(s.g, d.g),
        ch(s.b, d.b),
        (out * 255.0).round() as u8,
    ]
}

#[test]
fn translucent_over_translucent_matches_the_float_formula() {
    for sa in (1..255).step_by(7) {
        for da in (1..255).step_by(11) {
            let s = Color::rgba(200, 30, 90, sa as u8);
            let d = Color::rgba(10, 240, 130, da as u8);
            let got = s.blend_over(d);
            let want = exact(s, d);
            for (g, w) in [got.r, got.g, got.b, got.a].into_iter().zip(want) {
                assert!(g.abs_diff(w) <= 1, "sa {sa} da {da}: {got:?} vs {want:?}");
            }
        }
    }
}

#[test]
fn anything_over_nothing_is_itself() {
    let s = Color::rgba(12, 34, 56, 78);
    assert_eq!(s.blend_over(Color::TRANSPARENT), s);
}
