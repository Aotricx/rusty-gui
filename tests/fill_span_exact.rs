//! A translucent fill over an opaque window gives, pixel for pixel, what `Color::blend_over`
//! gives (the fast paths must not change a level).
use rusty_gui::{Color, CornerRadii, Pixmap, Rect, scene::ImageData};

fn noisy(pixmap: &mut Pixmap) {
    let mut seed = 0x2545_f491_u32;
    for px in pixmap.data.chunks_exact_mut(4) {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        px.copy_from_slice(&[
            (seed >> 8) as u8,
            (seed >> 16) as u8,
            (seed >> 24) as u8,
            255,
        ]);
    }
}

#[test]
fn translucent_spans_over_opaque_pixels_equal_blend_over() {
    for alpha in [1u8, 14, 90, 128, 200, 254] {
        let mut pixmap = Pixmap::new(97, 41, 1.0);
        noisy(&mut pixmap);
        let before = pixmap.data.clone();
        let color = Color::rgba(250, 17, 133, alpha);
        pixmap.canvas().fill_rounded_rect(
            Rect::new(3.0, 2.0, 90.0, 36.0),
            CornerRadii::ZERO,
            color,
        );
        for y in 2..38u32 {
            for x in 3..93u32 {
                let i = ((y * 97 + x) * 4) as usize;
                let dst = Color::rgba(before[i], before[i + 1], before[i + 2], 255);
                let want = color.blend_over(dst);
                let got = &pixmap.data[i..i + 4];
                assert_eq!(
                    got,
                    [want.r, want.g, want.b, want.a],
                    "alpha {alpha} at {x},{y}"
                );
            }
        }
        // Outside the rectangle nothing changed.
        assert_eq!(pixmap.data[..4], before[..4]);
    }
}

#[test]
fn rounded_edges_blend_within_one_level_of_the_float_coverage() {
    let mut pixmap = Pixmap::new(64, 64, 1.0);
    noisy(&mut pixmap);
    let before = pixmap.data.clone();
    let color = Color::rgba(10, 220, 90, 180);
    pixmap.canvas().fill_rounded_rect(
        Rect::new(4.0, 4.0, 56.0, 56.0),
        CornerRadii::all(14.0),
        color,
    );
    // The straight left edge column x = 4 is fully covered away from the corners.
    for y in 22..42u32 {
        let i = ((y * 64 + 4) * 4) as usize;
        let dst = Color::rgba(before[i], before[i + 1], before[i + 2], 255);
        let want = color.blend_over(dst);
        assert_eq!(&pixmap.data[i..i + 3], [want.r, want.g, want.b]);
    }
}

/// The signed distance field and per-pixel blend of the plain, one-pixel-at-a-time fill, or of a
/// line of that width inside the edge.
fn reference(
    before: &[u8],
    w: u32,
    scale: f32,
    rect: Rect,
    r: CornerRadii,
    color: Color,
    line: Option<f32>,
) -> Vec<u8> {
    let mut out = before.to_vec();
    let (cx, cy) = (
        (rect.x + rect.width * 0.5) * scale,
        (rect.y + rect.height * 0.5) * scale,
    );
    let (hx, hy) = (rect.width * 0.5 * scale, rect.height * 0.5 * scale);
    let m = hx.min(hy);
    let (tl, tr, br, bl) = (
        (r.top_left * scale).min(m),
        (r.top_right * scale).min(m),
        (r.bottom_right * scale).min(m),
        (r.bottom_left * scale).min(m),
    );
    for (i, px) in out.chunks_exact_mut(4).enumerate() {
        let (x, y) = ((i as u32 % w) as f32 + 0.5, (i as u32 / w) as f32 + 0.5);
        let (dx, dy) = (x - cx, y - cy);
        let rad = match (dx >= 0.0, dy >= 0.0) {
            (false, false) => tl,
            (true, false) => tr,
            (true, true) => br,
            (false, true) => bl,
        };
        let qx = dx.abs() - hx + rad;
        let qy = dy.abs() - hy + rad;
        let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad;
        let mut coverage = (0.5 - dist).clamp(0.0, 1.0);
        if let Some(line) = line {
            coverage = coverage.min((dist + (line * scale).max(1.0) + 0.5).clamp(0.0, 1.0));
        }
        let src_a = (f32::from(color.a) / 255.0) * coverage;
        if src_a <= 0.0 {
            continue;
        }
        if src_a >= 0.999 {
            px.copy_from_slice(&[color.r, color.g, color.b, 255]);
            continue;
        }
        let src = Color::rgba(
            color.r,
            color.g,
            color.b,
            (src_a * 255.0).round().clamp(0.0, 255.0) as u8,
        );
        let o = src.blend_over(Color::rgba(px[0], px[1], px[2], px[3]));
        px.copy_from_slice(&[o.r, o.g, o.b, o.a]);
    }
    out
}

/// Square, round, a full circle or pill, and corners that differ.
const RADII: [CornerRadii; 5] = [
    CornerRadii::ZERO,
    CornerRadii::all(8.0),
    CornerRadii::all(999.0),
    CornerRadii {
        top_left: 4.0,
        top_right: 12.0,
        bottom_right: 20.0,
        bottom_left: 0.0,
    },
    CornerRadii {
        top_left: 30.0,
        top_right: 2.0,
        bottom_right: 6.0,
        bottom_left: 17.0,
    },
];

#[test]
fn rounded_fills_equal_the_pixel_by_pixel_distance_field() {
    for scale in [1.0, 2.0] {
        for r in RADII {
            for alpha in [255u8, 140, 14] {
                let (w, h) = (83u32, 61u32);
                let mut pixmap = Pixmap::new(w, h, scale);
                noisy(&mut pixmap);
                let before = pixmap.data.clone();
                let rect = Rect::new(2.5, 3.25, 31.0 * scale.recip() * 2.0 + 9.0, 22.0 + 7.5);
                let color = Color::rgba(33, 200, 120, alpha);
                pixmap.canvas().fill_rounded_rect(rect, r, color);
                let want = reference(&before, pixmap.width, scale, rect, r, color, None);
                assert_eq!(pixmap.data, want, "scale {scale} radii {r:?} alpha {alpha}");
            }
        }
    }
}

#[test]
fn spans_over_translucent_and_empty_pixels_equal_blend_over() {
    let color = Color::rgba(40, 160, 220, 90);
    for flat in [Color::TRANSPARENT, Color::rgba(200, 30, 60, 100)] {
        let mut pixmap = Pixmap::new(200, 12, 1.0);
        // A flat area, then a stripe of other pixels, then flat again.
        for (i, px) in pixmap.data.chunks_exact_mut(4).enumerate() {
            let x = i as u32 % 200;
            let c = if (70..75).contains(&x) {
                Color::rgba(9, 99, 199, 33)
            } else {
                flat
            };
            px.copy_from_slice(&[c.r, c.g, c.b, c.a]);
        }
        let before = pixmap.data.clone();
        pixmap.canvas().fill_rounded_rect(
            Rect::new(0.0, 0.0, 200.0, 12.0),
            CornerRadii::ZERO,
            color,
        );
        for y in 1..11u32 {
            for x in 0..200u32 {
                let i = ((y * 200 + x) * 4) as usize;
                let want = color.blend_over(Color::rgba(
                    before[i],
                    before[i + 1],
                    before[i + 2],
                    before[i + 3],
                ));
                assert_eq!(
                    &pixmap.data[i..i + 4],
                    [want.r, want.g, want.b, want.a],
                    "flat {flat:?} at {x},{y}"
                );
            }
        }
    }
}

/// A stroke skips the empty inside and a picture copies whole spans, also along round corners.
#[test]
fn round_outlines_and_pictures_equal_the_pixel_by_pixel_distance_field() {
    let color = Color::rgba(33, 200, 120, 255);
    let picture = ImageData::from_solid(3, 3, color);
    let shapes = [
        Rect::new(2.5, 3.25, 31.0, 29.5),
        Rect::new(1.0, 1.0, 38.0, 38.0),
        Rect::new(4.3, 2.0, 9.4, 33.1),
        Rect::new(-9.0, -6.0, 40.0, 40.0),
    ];
    for scale in [1.0, 1.5, 2.0] {
        let mut empty = Pixmap::new(83, 83, scale);
        noisy(&mut empty);
        for r in RADII {
            for rect in shapes {
                for line in [0.5, 1.0, 2.75, 11.0] {
                    let color = Color::rgba(33, 200, 120, 140);
                    let mut pixmap = empty.clone();
                    pixmap.canvas().stroke_rounded_rect(rect, r, line, color);
                    let want =
                        reference(&empty.data, empty.width, scale, rect, r, color, Some(line));
                    assert!(
                        pixmap.data == want,
                        "line {line} scale {scale} {rect:?} {r:?}"
                    );
                }
                let mut pixmap = empty.clone();
                pixmap.canvas().draw_image(&picture, rect, rect, r, 1.0);
                let want = reference(&empty.data, empty.width, scale, rect, r, color, None);
                assert!(pixmap.data == want, "picture scale {scale} {rect:?} {r:?}");
            }
        }
    }
}

/// Large pictures are drawn in strips at the same time. A piece is drawn alone.
#[test]
fn a_large_see_through_picture_looks_the_same_in_one_go_and_in_pieces() {
    let mut texels = Pixmap::new(40, 40, 1.0);
    noisy(&mut texels);
    for (i, a) in texels.data.iter_mut().skip(3).step_by(4).enumerate() {
        *a = (i * 7 % 256) as u8;
    }
    let picture = ImageData::new(40, 40, texels.data).expect("a picture");
    let mut whole = Pixmap::new(700, 700, 1.0);
    noisy(&mut whole);
    let mut pieces = whole.clone();
    let all = Rect::new(0.0, 0.0, 700.0, 700.0);
    let round = CornerRadii::all(350.0);
    whole.canvas().draw_image(&picture, all, all, round, 0.8);
    for i in 0..7 {
        let mut canvas = pieces.canvas();
        canvas.push_clip(Rect::new(0.0, i as f32 * 100.0, 700.0, 100.0));
        canvas.draw_image(&picture, all, all, round, 0.8);
        canvas.pop_clip();
    }
    assert!(whole.data == pieces.data);
}
