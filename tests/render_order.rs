//! Z-order independent batching: reordered replay must be pixel identical to strict painter
//! order, and the level assignment must satisfy its invariants.
mod common;
#[path = "../examples/gallery.rs"]
pub mod gallery;

use common::{Rng, SCENE_H, SCENE_W, random_scene};
use gallery::GalleryApp;
use rusty_gui::{
    platform::headless::HeadlessHost,
    renderer::CpuRenderer,
    scene::{Scene, SceneBuilder, sequential_draw_calls},
    *,
};

fn render_both(scene: &Scene, w: u32, h: u32, scale: f32) -> (Pixmap, Pixmap) {
    let mut a = Pixmap::new(w, h, scale);
    let mut b = Pixmap::new(w, h, scale);
    CpuRenderer::replay_sequential_to_canvas(scene, &mut a.canvas());
    CpuRenderer::replay_to_canvas(scene, &mut b.canvas());
    (a, b)
}

#[test]
fn reordered_replay_is_pixel_identical_on_random_scenes() {
    for seed in 1..=40u64 {
        let count = 20 + (seed as usize * 7) % 120;
        let scene = random_scene(seed, count);
        for scale in [1., 2.] {
            let (a, b) = render_both(&scene, SCENE_W as u32, SCENE_H as u32, scale);
            assert!(
                a.data == b.data,
                "seed {seed} scale {scale}: reordered replay differs"
            );
        }
    }
}

#[test]
fn levels_respect_overlap_order() {
    for seed in 1..=20u64 {
        let scene = random_scene(seed * 31, 150);
        let plan = scene.render_plan();
        let draws: Vec<usize> = (0..scene.commands.len())
            .filter(|&i| !scene.commands[i].bounds.is_empty())
            .collect();
        for (n, &i) in draws.iter().enumerate() {
            for &j in &draws[n + 1..] {
                let (a, b) = (scene.commands[i].bounds, scene.commands[j].bounds);
                let overlap =
                    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom();
                if overlap {
                    assert!(
                        plan.levels[j] > plan.levels[i],
                        "seed {seed}: later overlapping command {j} not above {i}"
                    );
                }
            }
        }
        // Plan covers every drawing command exactly once and batches tile the order.
        assert_eq!(plan.order.len(), draws.len());
        let covered: usize = plan.batches.iter().map(|b| b.range.len()).sum();
        assert_eq!(covered, plan.order.len());
        assert!(plan.draw_calls() <= sequential_draw_calls(&scene.commands));
    }
}

#[test]
fn disjoint_interleaved_kinds_merge() {
    // quad, text, quad, text ... in disjoint cells: sequential = 2n calls, planned = 2.
    let mut b = SceneBuilder::with_background(Color::WHITE);
    let mut rng = Rng::new(7);
    for i in 0..8 {
        let x = 10.0 + 60.0 * (i % 4) as f32;
        let y = 10.0 + 50.0 * (i / 4) as f32;
        b.quad(scene::Quad::filled(
            Rect::new(x, y, 40.0, 20.0),
            CornerRadii::all(4.0),
            rng.color(false),
        ));
        b.text(scene::TextRun::new(
            "Hi",
            Point::new(x + 4.0, y + 20.0),
            12.0,
            FontWeight::Regular,
            Color::BLACK,
        ));
    }
    let scene = b.finish();
    let plan = scene.render_plan();
    assert!(sequential_draw_calls(&scene.commands) >= 15);
    assert_eq!(plan.draw_calls(), 2, "{:?}", plan.batches);
    let (a, b) = render_both(&scene, 260, 120, 2.);
    assert!(a.data == b.data);
}

#[test]
fn gallery_sections_reorder_identically_and_report_draw_calls() {
    let mut total = (0usize, 0usize);
    for section in ["themes", "controls", "surfaces", "data", "overlays"] {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let gallery = GalleryApp::new(section, mode);
            let theme = gallery.active_theme.clone();
            let mut host = HeadlessHost::new(gallery, theme, 1200, 840, 2., false)
                .with_padding(Insets::all(0.));
            let scene = host.record_scene();
            let (a, b) = render_both(&scene, 1200, 840, 2.);
            assert!(a.data == b.data, "gallery {section} {mode:?} differs");
            let before = sequential_draw_calls(&scene.commands);
            let after = scene.render_plan().draw_calls();
            assert!(after <= before + before / 10, "{section}");
            println!(
                "DRAWCALLS {section} {mode:?}: commands={} sequential={before} planned={after}",
                scene.commands.len()
            );
            total.0 += before;
            total.1 += after;
        }
    }
    println!("DRAWCALLS total sequential={} planned={}", total.0, total.1);
}
