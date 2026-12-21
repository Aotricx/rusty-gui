//! Backdrop-sized draws: an opaque image blit and a border stroke over a large rectangle skip the
//! pixels whose result is known, and must still match a per-pixel reference.

use rusty_gui::prelude::*;
use rusty_gui::scene::ImageData;

#[allow(clippy::expect_used)] // Malformed test fixtures should fail immediately.
fn gradient(w: u32, h: u32) -> ImageData {
    let mut rgba = Vec::new();
    for y in 0..h {
        for x in 0..w {
            rgba.extend_from_slice(&[
                (x * 255 / (w - 1)) as u8,
                (y * 255 / (h - 1)) as u8,
                ((x + y) * 7 % 256) as u8,
                255,
            ]);
        }
    }
    ImageData::new(w, h, rgba).expect("image")
}

/// Float bilinear sample at the centre of physical pixel `(px, py)` of a pixmap the image fills.
fn reference(img: &ImageData, pw: u32, ph: u32, px: u32, py: u32) -> [f32; 3] {
    let (w, h) = (img.width(), img.height());
    let u = (px as f32 + 0.5) / pw as f32;
    let v = (py as f32 + 0.5) / ph as f32;
    let sx = (u * w as f32 - 0.5).clamp(0.0, (w - 1) as f32);
    let sy = (v * h as f32 - 0.5).clamp(0.0, (h - 1) as f32);
    let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (sx - x0 as f32, sy - y0 as f32);
    let at = |x: u32, y: u32, c: usize| f32::from(img.rgba()[((y * w + x) * 4) as usize + c]);
    let mut out = [0.0; 3];
    for (c, o) in out.iter_mut().enumerate() {
        let top = at(x0, y0, c) * (1.0 - tx) + at(x1, y0, c) * tx;
        let bot = at(x0, y1, c) * (1.0 - tx) + at(x1, y1, c) * tx;
        *o = top * (1.0 - ty) + bot * ty;
    }
    out
}

fn check(logical_w: u32, logical_h: u32) {
    let img = gradient(37, 23);
    let mut p = Pixmap::new(logical_w, logical_h, 2.0);
    let r = Rect::new(0.0, 0.0, logical_w as f32, logical_h as f32);
    {
        let mut c = p.canvas();
        c.clear(Color::rgb(9, 9, 9));
        c.draw_image(&img, r, r, CornerRadii::ZERO, 1.0);
    }
    for (px, py) in [
        (0, 0),
        (1, 1),
        (p.width - 1, p.height - 1),
        (p.width / 2, p.height / 2),
        (p.width / 3, p.height / 5),
        (p.width - 2, 3),
    ] {
        let want = reference(&img, p.width, p.height, px, py);
        let got = p.pixel(px, py);
        for (g, w) in [got.r, got.g, got.b].into_iter().zip(want) {
            assert!(
                (f32::from(g) - w).abs() <= 1.01,
                "({px},{py}) got {g} want {w}"
            );
        }
        assert_eq!(got.a, 255);
    }
}

#[test]
fn an_opaque_image_matches_a_float_bilinear_reference() {
    check(40, 30);
}

#[test]
fn a_backdrop_sized_image_drawn_on_several_threads_matches_too() {
    // Far above the parallel threshold: 2560 x 1600 device pixels.
    check(1280, 800);
}

#[test]
fn rounded_image_corners_stay_background_and_the_middle_is_drawn() {
    let img = gradient(16, 16);
    let mut p = Pixmap::new(200, 120, 1.0);
    let r = Rect::new(0.0, 0.0, 200.0, 120.0);
    {
        let mut c = p.canvas();
        c.clear(Color::rgb(0, 0, 0));
        c.draw_image(&img, r, r, CornerRadii::all(30.0), 1.0);
    }
    assert_eq!(p.pixel(0, 0), Color::rgb(0, 0, 0), "outside the corner arc");
    assert_ne!(p.pixel(100, 60), Color::rgb(0, 0, 0));
    assert_ne!(
        p.pixel(100, 0),
        Color::rgb(0, 0, 0),
        "the straight top edge is drawn"
    );
}

fn sd(px: f32, py: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = px.abs() - hx + r;
    let qy = py.abs() - hy + r;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

#[test]
fn a_stroke_paints_exactly_the_pixels_with_border_coverage() {
    for (scale, radius, width) in [
        (1.0_f32, 12.0_f32, 2.0_f32),
        (2.0, 0.0, 1.0),
        (2.0, 40.0, 3.0),
    ] {
        let (lw, lh) = (180u32, 100u32);
        let mut p = Pixmap::new(lw, lh, scale);
        let rect = Rect::new(5.0, 7.0, 170.0, 86.0);
        {
            let mut c = p.canvas();
            c.clear(Color::rgb(0, 0, 0));
            c.stroke_rounded_rect(
                rect,
                CornerRadii::all(radius),
                width,
                Color::rgb(255, 255, 255),
            );
        }
        let (cx, cy) = (
            (rect.x + rect.width / 2.0) * scale,
            (rect.y + rect.height / 2.0) * scale,
        );
        let (hx, hy) = (rect.width / 2.0 * scale, rect.height / 2.0 * scale);
        let r = (radius * scale).min(hx.min(hy));
        let sw = (width * scale).max(1.0);
        for y in 0..p.height {
            for x in 0..p.width {
                let d = sd(x as f32 + 0.5 - cx, y as f32 + 0.5 - cy, hx, hy, r);
                let cov = (0.5 - d)
                    .clamp(0.0, 1.0)
                    .min((d + sw + 0.5).clamp(0.0, 1.0));
                if cov < 0.004 && cov > 0.0 {
                    continue; // rounds to no visible change
                }
                let painted = p.pixel(x, y) != Color::rgb(0, 0, 0);
                assert_eq!(
                    painted,
                    cov > 0.0,
                    "scale {scale} r {radius} ({x},{y}) cov {cov}"
                );
            }
        }
    }
}
