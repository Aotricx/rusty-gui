//! Release-mode timing budgets for full-window 2x layers and backdrop blur.
//! Debug builds only check correctness; budgets apply under `--release`.
//!
//! Measured at 1280x800 logical (2560x1600 physical), best of 9: Apple-silicon Mac blur 3.7 ms,
//! frosted 9.4 ms, layer 3.4 ms, rotated layer 6.0 ms; shared 48-thread Linux server blur
//! 11 ms, frosted 19 ms, layer 11 ms, rotated 21 ms. Budgets leave headroom for loaded CI.

use rusty_gui::prelude::*;
use std::time::Instant;

const W: u32 = 1280;
const H: u32 = 800;

fn scene() -> Pixmap {
    let mut p = Pixmap::new(W, H, 2.0);
    let mut c = p.canvas();
    c.clear(Color::rgb(20, 24, 32));
    for i in 0..40 {
        let x = (i * 31) as f32 % W as f32;
        c.fill_rounded_rect(
            Rect::new(x, (i * 17) as f32, 240.0, 90.0),
            CornerRadii::all(12.0),
            Color::rgb((i * 6) as u8, 120, 200 - (i * 4) as u8),
        );
    }
    drop(c);
    p
}

fn budget_ms(release_ms: f64) -> f64 {
    if cfg!(debug_assertions) {
        f64::INFINITY
    } else {
        release_ms
    }
}

/// Timing tests must not compete with each other for cores.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn best_of(runs: usize, mut f: impl FnMut()) -> f64 {
    // Without a budget there is no best run to look for.
    let runs = if cfg!(debug_assertions) { 1 } else { runs };
    (0..runs)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn full_window_blur_fits_a_frame() {
    let _serial = serial();
    let mut p = scene();
    let full = Rect::new(0.0, 0.0, W as f32, H as f32);
    let ms = best_of(9, || {
        let mut c = p.canvas();
        c.blur_backdrop(full, CornerRadii::all(0.0), 24.0);
    });
    eprintln!("full-window 2x blur_backdrop: {ms:.2} ms");
    assert!(ms < budget_ms(20.0), "blur took {ms:.2} ms");
}

#[test]
fn full_window_frosted_surface_fits_a_frame() {
    let _serial = serial();
    let mut p = scene();
    let full = Rect::new(0.0, 0.0, W as f32, H as f32);
    let ms = best_of(9, || {
        let mut c = p.canvas();
        c.draw_frosted(
            full,
            CornerRadii::all(16.0),
            24.0,
            Color::rgba(255, 255, 255, 40),
        );
    });
    eprintln!("full-window 2x draw_frosted: {ms:.2} ms");
    assert!(ms < budget_ms(30.0), "frosted took {ms:.2} ms");
}

#[test]
fn full_window_draw_layer_fits_a_frame() {
    let _serial = serial();
    let mut p = scene();
    let full = Rect::new(0.0, 0.0, W as f32, H as f32);
    let identity = Transform2D::IDENTITY;
    let ms = best_of(9, || {
        let mut c = p.canvas();
        c.draw_layer(full, identity, 0.9, |l| {
            l.fill_rounded_rect(
                Rect::new(40.0, 40.0, 600.0, 400.0),
                CornerRadii::all(16.0),
                Color::rgb(240, 240, 250),
            );
        });
    });
    eprintln!("full-window 2x draw_layer (opacity): {ms:.2} ms");
    assert!(ms < budget_ms(20.0), "layer took {ms:.2} ms");

    let rotate = Transform2D::rotate_about(0.05, full.center());
    let ms = best_of(9, || {
        let mut c = p.canvas();
        c.draw_layer(full, rotate, 1.0, |l| {
            l.fill_rect(
                Rect::new(100.0, 100.0, 800.0, 500.0),
                Color::rgb(10, 200, 90),
            );
        });
    });
    eprintln!("full-window 2x draw_layer (rotated): {ms:.2} ms");
    assert!(ms < budget_ms(35.0), "rotated layer took {ms:.2} ms");
}

#[test]
fn reduced_resolution_blur_matches_the_expected_shape() {
    // Left half black, right half white, fully opaque, 2x scale.
    let mut p = Pixmap::new(200, 100, 2.0);
    {
        let mut c = p.canvas();
        c.clear(Color::rgb(0, 0, 0));
        c.fill_rect(
            Rect::new(100.0, 0.0, 100.0, 100.0),
            Color::rgb(255, 255, 255),
        );
    }
    p.blur(24.0);
    let row = 100;
    let lum = |x: u32| u32::from(p.pixel(x, row).r);
    // Flat regions far from the edge are untouched and the edge replicates (no darkening).
    assert_eq!(lum(0), 0);
    assert_eq!(lum(399), 255);
    // Monotonic smooth ramp through the middle, near mid-grey at the seam.
    let mut last = 0;
    for x in (0..400).step_by(4) {
        let v = lum(x);
        assert!(
            v + 1 >= last,
            "ramp must not decrease: {last} -> {v} at {x}"
        );
        last = v;
    }
    assert!((110..=145).contains(&lum(200)), "seam is {}", lum(200));
    for x in [0, 150, 200, 250, 399] {
        assert_eq!(p.pixel(x, row).a, 255, "opaque stays opaque");
    }

    // Transparent pixels never bleed colour into a translucent halo.
    let mut q = Pixmap::new(120, 120, 2.0);
    q.canvas()
        .fill_rect(Rect::new(40.0, 40.0, 40.0, 40.0), Color::rgb(255, 0, 0));
    q.blur(24.0);
    let halo = q.pixel(60, 120);
    assert!(halo.a > 0 && halo.a < 255);
    assert!(halo.r >= 250 && halo.g <= 5 && halo.b <= 5, "{halo:?}");
}

#[test]
fn pixel_aligned_layer_blit_is_exact() {
    let mut p = Pixmap::new(64, 64, 2.0);
    p.canvas().clear(Color::rgb(10, 20, 30));
    p.canvas().draw_layer(
        Rect::new(4.0, 4.0, 16.0, 16.0),
        Transform2D::IDENTITY,
        1.0,
        |l| l.fill_rect(Rect::new(8.0, 8.0, 4.0, 4.0), Color::rgb(200, 100, 50)),
    );
    assert_eq!(p.pixel(18, 18), Color::rgb(200, 100, 50));
    assert_eq!(p.pixel(10, 10), Color::rgb(10, 20, 30));
}
