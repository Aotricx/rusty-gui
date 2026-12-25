//! Damage-driven presentation: for sequences of scene edits, partial re-rendering must equal
//! a full render byte for byte, and pixel rectangles must cover every changed pixel.
mod common;

use common::{Rng, SCENE_H, SCENE_W, random_images, random_primitive};
use rusty_gui::renderer::{
    CpuRenderer, CpuSurface, DamagePresenter, PhysicalSize, Renderer, damage_pixel_rects,
};
use rusty_gui::scene::{Damage, Scene, SceneBuilder};
use rusty_gui::{Color, Rect};

fn build(seeds: &[u64], image_seed: u64, background: Color) -> Scene {
    let images = random_images(&mut Rng::new(image_seed));
    let mut b = SceneBuilder::with_background(background);
    for &seed in seeds {
        random_primitive(&mut b, &mut Rng::new(seed), &images);
    }
    b.finish()
}

fn full_render(scene: &Scene, size: PhysicalSize, scale: f32) -> CpuSurface {
    let mut surface =
        CpuSurface::from_physical(size, scale).unwrap_or_else(|e| panic!("surface: {e:?}"));
    CpuRenderer::new()
        .render(&mut surface, scene, &Damage::Full)
        .unwrap_or_else(|e| panic!("render: {e:?}"));
    surface
}

fn partial_rerender_equals_full_render_over_edit_sequences(scale: f32) {
    let bg = Color::rgb(240, 240, 244);
    let size = PhysicalSize::new((SCENE_W * scale) as u32, (SCENE_H * scale) as u32);
    for run in 0..6u64 {
        let mut rng = Rng::new(1000 + run);
        let mut seeds: Vec<u64> = (0..40).map(|_| rng.next_u64()).collect();
        let image_seed = rng.next_u64();
        let mut presenter =
            DamagePresenter::new(size, scale).unwrap_or_else(|e| panic!("presenter: {e:?}"));
        let mut skipped = 0;
        let mut partial = 0;
        for step in 0..14 {
            match rng.below(6) {
                0 => {} // unchanged frame
                1 => {
                    let i = rng.below(seeds.len() as u32) as usize;
                    seeds[i] = rng.next_u64();
                }
                2 => seeds.push(rng.next_u64()),
                3 if seeds.len() > 5 => {
                    let i = rng.below(seeds.len() as u32) as usize;
                    seeds.remove(i);
                }
                4 => {
                    let i = rng.below(seeds.len() as u32 + 1) as usize;
                    seeds.insert(i, rng.next_u64());
                }
                _ => {
                    let n = seeds.len();
                    for _ in 0..3 {
                        let i = rng.below(n as u32) as usize;
                        seeds[i] = rng.next_u64();
                    }
                }
            }
            let scene = build(&seeds, image_seed, bg);
            let before = presenter.surface().pixmap.data.clone();
            let frame = presenter
                .render(&scene)
                .unwrap_or_else(|e| panic!("frame: {e:?}"));
            let expected = full_render(&scene, size, scale);
            assert!(
                presenter.surface().pixmap.data == expected.pixmap.data,
                "scale {scale} run {run} step {step}: partial render differs from full"
            );
            match frame.damage {
                Damage::None => {
                    skipped += 1;
                    assert!(frame.rects.is_empty());
                }
                Damage::Regions(_) => partial += 1,
                Damage::Full => {}
            }
            // Every pixel that changed must be inside a reported rectangle.
            if step > 0 {
                let w = size.width as usize;
                for (i, (a, b)) in before
                    .chunks_exact(4)
                    .zip(presenter.surface().pixmap.data.chunks_exact(4))
                    .enumerate()
                {
                    if a != b {
                        let (x, y) = ((i % w) as u32, (i / w) as u32);
                        assert!(
                            frame.rects.iter().any(|r| x >= r.x
                                && x < r.x + r.width
                                && y >= r.y
                                && y < r.y + r.height),
                            "scale {scale} run {run} step {step}: changed pixel ({x},{y}) outside rects"
                        );
                    }
                }
            }
        }
        println!("scale {scale} run {run}: skipped={skipped} partial={partial}");
    }
}

#[test]
fn partial_rerender_equals_full_render_at_one_pixel_a_point() {
    partial_rerender_equals_full_render_over_edit_sequences(1.);
}

#[test]
fn partial_rerender_equals_full_render_at_two_pixels_a_point() {
    partial_rerender_equals_full_render_over_edit_sequences(2.);
}

#[test]
fn partial_rerender_equals_full_render_at_one_and_a_half_pixels_a_point() {
    partial_rerender_equals_full_render_over_edit_sequences(1.5);
}

#[test]
fn identical_scene_is_skipped_and_background_change_is_full() {
    let size = PhysicalSize::new(320, 240);
    let mut presenter =
        DamagePresenter::new(size, 1.).unwrap_or_else(|e| panic!("presenter: {e:?}"));
    let seeds = [1, 2, 3];
    let a = build(&seeds, 9, Color::WHITE);
    assert_eq!(
        presenter
            .render(&a)
            .unwrap_or_else(|e| panic!("f: {e:?}"))
            .damage,
        Damage::Full
    );
    let second = presenter.render(&a).unwrap_or_else(|e| panic!("f: {e:?}"));
    assert_eq!(second.damage, Damage::None);
    assert!(second.rects.is_empty());
    assert_eq!(second.stats.dirty_tiles, 0);
    let b = build(&seeds, 9, Color::BLACK);
    assert_eq!(
        presenter
            .render(&b)
            .unwrap_or_else(|e| panic!("f: {e:?}"))
            .damage,
        Damage::Full
    );
    presenter
        .resize(PhysicalSize::new(200, 100), 1.)
        .unwrap_or_else(|e| panic!("resize: {e:?}"));
    let f = presenter.render(&b).unwrap_or_else(|e| panic!("f: {e:?}"));
    assert_eq!(f.damage, Damage::Full);
    assert_eq!(f.rects.len(), 1);
    assert_eq!((f.rects[0].width, f.rects[0].height), (200, 100));
}

#[test]
fn pixel_rects_are_clamped_merged_and_aligned_outward() {
    let size = PhysicalSize::new(200, 100);
    let r = damage_pixel_rects(
        &Damage::Regions(vec![
            Rect::new(10.2, 10.2, 5.0, 5.0),
            Rect::new(14.0, 12.0, 10.0, 4.0),
            Rect::new(190.0, 90.0, 50.0, 50.0),
        ]),
        1.,
        size,
    );
    assert_eq!(r.len(), 2);
    assert_eq!((r[0].x, r[0].y), (10, 10));
    assert!(r[0].x + r[0].width >= 24 && r[0].y + r[0].height >= 16);
    assert_eq!(r[1].x + r[1].width, 200);
    assert_eq!(r[1].y + r[1].height, 100);
    assert!(damage_pixel_rects(&Damage::None, 1., size).is_empty());
    // Mostly-dirty surfaces collapse into one full blit.
    let big = damage_pixel_rects(
        &Damage::Regions(vec![Rect::new(0.0, 0.0, 200.0, 90.0)]),
        1.,
        size,
    );
    assert_eq!(big.len(), 1);
    assert_eq!((big[0].width, big[0].height), (200, 100));
}

#[test]
fn partial_bgra_conversion_and_crop_touch_only_the_rect() {
    use rusty_gui::renderer::{PixelRect, crop_rect, rgba_to_bgra_rects};
    let (w, h) = (6u32, 4u32);
    let src: Vec<u8> = (0..w * h * 4).map(|i| i as u8).collect();
    let mut dst = vec![0u8; src.len()];
    let r = PixelRect {
        x: 1,
        y: 1,
        width: 3,
        height: 2,
    };
    rgba_to_bgra_rects(&src, &mut dst, w, &[r]);
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            let inside = (1..4).contains(&x) && (1..3).contains(&y);
            let expect = if inside {
                [src[i + 2], src[i + 1], src[i], src[i + 3]]
            } else {
                [0; 4]
            };
            assert_eq!(&dst[i..i + 4], &expect);
        }
    }
    let mut out = Vec::new();
    crop_rect(&src, w, &r, &mut out);
    assert_eq!(out.len(), 3 * 2 * 4);
    assert_eq!(
        &out[..4],
        &src[((w + 1) * 4) as usize..((w + 1) * 4 + 4) as usize]
    );
}

#[test]
fn simultaneous_hover_and_caret_edits_do_not_dirty_intervening_panel() {
    use rusty_gui::{CornerRadii, scene::Quad};
    let size = PhysicalSize::new(1200, 800);
    let mut presenter = DamagePresenter::new(size, 2.).unwrap_or_else(|e| panic!("{e}"));
    let mut displayed = vec![0; 1200 * 800 * 4];
    for step in 0..8 {
        let mut b = SceneBuilder::with_background(Color::WHITE);
        let mut fill = |r, color| b.quad(Quad::filled(r, CornerRadii::ZERO, color));
        fill(Rect::new(8., 8., 60., 28.), Color::rgb(step * 20, 0, 0));
        // Stable content between two independent edits, including an insertion/removal.
        fill(Rect::new(0., 50., 600., 300.), Color::BLACK);
        if step % 2 == 0 {
            fill(Rect::new(550.5, 360., 1., 18.), Color::BLACK);
        }
        let scene = b.finish();
        let frame = presenter.render(&scene).unwrap_or_else(|e| panic!("{e}"));
        if step > 0 {
            assert_eq!(frame.rects.len(), 2);
            assert!(frame.stats.dirty_tiles < frame.stats.total_tiles / 10);
        }
        let src = &presenter.surface().pixmap.data;
        for r in frame.rects {
            for y in r.y..r.y + r.height {
                let start = ((y * size.width + r.x) * 4) as usize;
                let range = start..start + r.width as usize * 4;
                displayed[range.clone()].copy_from_slice(&src[range]);
            }
        }
        assert!(displayed == full_render(&scene, size, 2.).pixmap.data);
    }
}
