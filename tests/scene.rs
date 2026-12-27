//! Behavior tests for `Scene`, `SceneBuilder`, consecutive batching, and `DamageTracker`.

use std::sync::Arc;

use rusty_gui::scene::{
    BatchKey, BlendMode, CirclePrim, Damage, DamageTracker, ImageData, ImagePrim, LinePrim,
    PipelineKind, Primitive, Quad, Scene, SceneBuilder, Shadow, TextRun,
};
use rusty_gui::{Color, CornerRadii, FontWeight, LayerId, Point, Rect, ThemeMode};

#[test]
fn empty_scene_and_zero_area_geometry_are_safe() {
    let empty = SceneBuilder::new().finish();
    assert!(empty.commands.is_empty());
    assert!(empty.batches().is_empty());
    assert_eq!(empty.background, Color::TRANSPARENT);
    assert_eq!(empty.clips.len(), 1);
    assert_eq!(empty.transforms.len(), 1);

    let mut b = SceneBuilder::with_background(Color::rgb(20, 20, 24));
    b.quad(Quad::filled(
        Rect::ZERO,
        CornerRadii::all(8.0),
        Color::WHITE,
    ));
    b.quad(Quad::filled(
        Rect::new(10.0, 10.0, 0.0, 40.0),
        CornerRadii::ZERO,
        Color::WHITE,
    ));
    b.quad(Quad::filled(
        Rect::new(10.0, 10.0, 40.0, 40.0),
        CornerRadii::ZERO,
        Color::TRANSPARENT,
    ));
    b.elevation_shadow(Rect::ZERO, CornerRadii::all(8.0), 2, ThemeMode::Dark);
    b.elevation_shadow(
        Rect::new(10.0, 10.0, 40.0, 40.0),
        CornerRadii::all(8.0),
        0,
        ThemeMode::Dark,
    );
    b.line(LinePrim::new(
        Point::new(5.0, 5.0),
        Point::new(20.0, 20.0),
        0.0,
        Color::WHITE,
    ));
    b.circle(CirclePrim::new(Point::new(10.0, 10.0), 0.0, Color::WHITE));
    b.text(TextRun::new(
        "",
        Point::new(10.0, 10.0),
        14.0,
        FontWeight::Regular,
        Color::WHITE,
    ));
    b.quad(Quad::filled(
        Rect::new(f32::NAN, 10.0, 20.0, 20.0),
        CornerRadii::ZERO,
        Color::WHITE,
    ));

    let scene = b.finish();
    assert_eq!(scene.commands.len(), 9);
    for cmd in &scene.commands {
        assert!(
            cmd.bounds.is_empty(),
            "zero-area/invisible/non-finite command should have empty bounds: {:?}",
            cmd
        );
    }
}

#[test]
fn nested_clips_intersect_and_never_leak() {
    let mut b = SceneBuilder::new();
    let outer_quad = Rect::new(0.0, 0.0, 200.0, 200.0);

    // Command 0: unclipped
    b.quad(Quad::filled(outer_quad, CornerRadii::ZERO, Color::WHITE));

    let returned = b.with_clip(Rect::new(20.0, 20.0, 100.0, 100.0), |b| {
        // Command 1: clipped to (20, 20, 100, 100)
        b.quad(Quad::filled(outer_quad, CornerRadii::ZERO, Color::WHITE));

        b.with_clip(Rect::new(50.0, 40.0, 120.0, 120.0), |b| {
            // Command 2: intersected to (50, 40, 70, 80)
            b.quad(Quad::filled(outer_quad, CornerRadii::ZERO, Color::WHITE));

            b.with_clip(Rect::new(300.0, 300.0, 20.0, 20.0), |b| {
                // Command 3: disjoint nested clip -> empty bounds
                b.quad(Quad::filled(outer_quad, CornerRadii::ZERO, Color::WHITE));
            });

            // Command 4: restored to (50, 40, 70, 80)
            b.quad(Quad::filled(outer_quad, CornerRadii::ZERO, Color::WHITE));
        });

        // Command 5: restored to (20, 20, 100, 100)
        b.quad(Quad::filled(outer_quad, CornerRadii::ZERO, Color::WHITE));
        42_u32
    });

    assert_eq!(returned, 42);

    // Command 6: unclipped again (clip never leaked!)
    b.quad(Quad::filled(outer_quad, CornerRadii::ZERO, Color::WHITE));

    let scene = b.finish();
    assert_eq!(scene.commands.len(), 7);
    assert_eq!(scene.clip_rect(scene.commands[0].clip), None);
    assert_eq!(scene.commands[0].bounds, outer_quad);

    assert_eq!(
        scene.clip_rect(scene.commands[1].clip),
        Some(Rect::new(20.0, 20.0, 100.0, 100.0))
    );
    assert_eq!(
        scene.commands[1].bounds,
        Rect::new(20.0, 20.0, 100.0, 100.0)
    );

    assert_eq!(
        scene.clip_rect(scene.commands[2].clip),
        Some(Rect::new(50.0, 40.0, 70.0, 80.0))
    );
    assert_eq!(scene.commands[2].bounds, Rect::new(50.0, 40.0, 70.0, 80.0));

    assert_eq!(scene.clip_rect(scene.commands[3].clip), Some(Rect::ZERO));
    assert!(scene.commands[3].bounds.is_empty());

    assert_eq!(
        scene.clip_rect(scene.commands[4].clip),
        Some(Rect::new(50.0, 40.0, 70.0, 80.0))
    );
    assert_eq!(
        scene.clip_rect(scene.commands[5].clip),
        Some(Rect::new(20.0, 20.0, 100.0, 100.0))
    );
    assert_eq!(scene.clip_rect(scene.commands[6].clip), None);
    assert_eq!(scene.commands[6].bounds, outer_quad);
}

#[test]
fn nested_transforms_compose_and_restore_cleanly() {
    let mut b = SceneBuilder::new();
    let local_rect = Rect::new(5.0, 10.0, 30.0, 20.0);

    b.quad(Quad::filled(local_rect, CornerRadii::ZERO, Color::WHITE));

    b.with_transform(Point::new(100.0, 50.0), |b| {
        b.quad(Quad::filled(local_rect, CornerRadii::ZERO, Color::WHITE));

        b.with_transform(Point::new(-20.0, 15.0), |b| {
            // Cumulative translation is (80, 65).
            b.quad(Quad::filled(local_rect, CornerRadii::ZERO, Color::WHITE));
            // Clip inside transform is also translated into window space.
            b.with_clip(Rect::new(0.0, 0.0, 20.0, 20.0), |b| {
                b.quad(Quad::filled(local_rect, CornerRadii::ZERO, Color::WHITE));
            });
        });

        // Restored to (100, 50).
        b.quad(Quad::filled(local_rect, CornerRadii::ZERO, Color::WHITE));
    });

    // Restored to (0, 0).
    b.quad(Quad::filled(local_rect, CornerRadii::ZERO, Color::WHITE));

    let scene = b.finish();
    assert_eq!(scene.commands.len(), 6);
    assert_eq!(
        scene.transform_offset(scene.commands[0].transform),
        Point::ZERO
    );
    assert_eq!(scene.commands[0].bounds, Rect::new(5.0, 10.0, 30.0, 20.0));

    assert_eq!(
        scene.transform_offset(scene.commands[1].transform),
        Point::new(100.0, 50.0)
    );
    assert_eq!(scene.commands[1].bounds, Rect::new(105.0, 60.0, 30.0, 20.0));

    assert_eq!(
        scene.transform_offset(scene.commands[2].transform),
        Point::new(80.0, 65.0)
    );
    assert_eq!(scene.commands[2].bounds, Rect::new(85.0, 75.0, 30.0, 20.0));

    // Clip (0, 0, 20, 20) translated by (80, 65) = (80, 65, 20, 20).
    // Intersected with quad (85, 75, 30, 20) = (85, 75, 15, 10).
    assert_eq!(
        scene.clip_rect(scene.commands[3].clip),
        Some(Rect::new(80.0, 65.0, 20.0, 20.0))
    );
    assert_eq!(scene.commands[3].bounds, Rect::new(85.0, 75.0, 15.0, 10.0));

    assert_eq!(
        scene.transform_offset(scene.commands[4].transform),
        Point::new(100.0, 50.0)
    );
    assert_eq!(
        scene.transform_offset(scene.commands[5].transform),
        Point::ZERO
    );
}

#[test]
fn layer_ordering_sorts_by_layer_then_insertion_order() {
    let mut b = SceneBuilder::new();
    let r = Rect::new(0.0, 0.0, 40.0, 40.0);

    // Deliberately record layers out of Z-order.
    b.with_layer(LayerId::TOOLTIP, |b| {
        b.quad(Quad::filled(r, CornerRadii::ZERO, Color::rgb(4, 0, 0)));
    });
    b.with_layer(LayerId::MODAL, |b| {
        b.quad(Quad::filled(r, CornerRadii::ZERO, Color::rgb(3, 1, 0)));
        b.quad(Quad::filled(r, CornerRadii::ZERO, Color::rgb(3, 2, 0)));
    });
    b.quad(Quad::filled(r, CornerRadii::ZERO, Color::rgb(1, 1, 0)));
    b.with_layer(LayerId::POPOVER, |b| {
        b.quad(Quad::filled(r, CornerRadii::ZERO, Color::rgb(2, 1, 0)));
    });
    b.quad(Quad::filled(r, CornerRadii::ZERO, Color::rgb(1, 2, 0)));

    let scene = b.finish();
    let layers_and_colors: Vec<(LayerId, Color)> = scene
        .commands
        .iter()
        .map(|cmd| {
            let color = match &cmd.primitive {
                Primitive::Quad(q) => q.fill,
                _ => Color::TRANSPARENT,
            };
            (cmd.layer, color)
        })
        .collect();

    assert_eq!(
        layers_and_colors,
        vec![
            (LayerId::BASE, Color::rgb(1, 1, 0)),
            (LayerId::BASE, Color::rgb(1, 2, 0)),
            (LayerId::POPOVER, Color::rgb(2, 1, 0)),
            (LayerId::MODAL, Color::rgb(3, 1, 0)),
            (LayerId::MODAL, Color::rgb(3, 2, 0)),
            (LayerId::TOOLTIP, Color::rgb(4, 0, 0)),
        ]
    );
    // Insertion order preserved within each layer.
    assert!(scene.commands[0].order < scene.commands[1].order);
    assert!(scene.commands[3].order < scene.commands[4].order);
}

#[test]
fn consecutive_batching_preserves_translucent_painter_order() {
    let mut b = SceneBuilder::new();
    let card = Rect::new(20.0, 20.0, 200.0, 120.0);
    let img_a = Arc::new(ImageData::from_solid(4, 4, Color::rgb(255, 0, 0)));
    let img_b = Arc::new(ImageData::from_solid(4, 4, Color::rgb(0, 255, 0)));

    // 2 consecutive quads (batch 0: 0..2)
    b.quad(Quad::filled(
        card,
        CornerRadii::all(12.0),
        Color::rgb(24, 24, 28),
    ));
    b.quad(Quad::filled(
        Rect::new(30.0, 30.0, 180.0, 40.0),
        CornerRadii::all(8.0),
        Color::rgba(60, 120, 255, 96),
    ));
    // Text interrupts quads (batch 1: 2..3)
    b.text(TextRun::new(
        "Hello",
        Point::new(36.0, 40.0),
        14.0,
        FontWeight::Medium,
        Color::WHITE,
    ));
    // Translucent selection quad AFTER text must NOT merge backward (batch 2: 3..4)
    b.quad(Quad::filled(
        Rect::new(36.0, 38.0, 50.0, 20.0),
        CornerRadii::all(4.0),
        Color::rgba(80, 160, 255, 110),
    ));
    // Second text after selection (batch 3: 4..5)
    b.text(TextRun::new(
        "Overlay",
        Point::new(40.0, 40.0),
        14.0,
        FontWeight::Regular,
        Color::WHITE,
    ));
    // Two images sharing the SAME Arc<ImageData> merge into 1 batch (batch 4: 5..7)
    b.image(ImagePrim::new(
        Rect::new(10.0, 10.0, 16.0, 16.0),
        CornerRadii::ZERO,
        1.0,
        Arc::clone(&img_a),
    ));
    b.image(ImagePrim::new(
        Rect::new(30.0, 10.0, 16.0, 16.0),
        CornerRadii::ZERO,
        0.8,
        Arc::clone(&img_a),
    ));
    // Different image texture starts a new batch (batch 5: 7..8)
    b.image(ImagePrim::new(
        Rect::new(50.0, 10.0, 16.0, 16.0),
        CornerRadii::ZERO,
        1.0,
        Arc::clone(&img_b),
    ));
    // Clip change splits quad batches (batch 6: 8..9)
    b.with_clip(Rect::new(0.0, 0.0, 100.0, 100.0), |b| {
        b.quad(Quad::filled(card, CornerRadii::ZERO, Color::WHITE));
    });

    let scene = b.finish();
    let batches = scene.batches();
    assert_eq!(batches.len(), 7);

    assert_eq!(batches[0].key.pipeline, PipelineKind::Quad);
    assert_eq!(batches[0].range, 0..2);
    assert_eq!(batches[1].key.pipeline, PipelineKind::Text);
    assert_eq!(batches[1].range, 2..3);
    assert_eq!(batches[2].key.pipeline, PipelineKind::Quad);
    assert_eq!(batches[2].range, 3..4);
    assert_eq!(batches[3].key.pipeline, PipelineKind::Text);
    assert_eq!(batches[3].range, 4..5);
    assert_eq!(
        batches[4].key,
        BatchKey {
            pipeline: PipelineKind::Image,
            clip: scene.commands[5].clip,
            layer: LayerId::BASE,
            texture: Some(img_a.texture_id()),
            blend: BlendMode::SourceOver,
        }
    );
    assert_eq!(batches[4].range, 5..7);
    assert_eq!(batches[5].key.texture, Some(img_b.texture_id()));
    assert_eq!(batches[5].range, 7..8);
    assert_eq!(batches[6].key.pipeline, PipelineKind::Quad);
    assert_eq!(batches[6].range, 8..9);
}

#[test]
fn owned_scene_replays_after_view_and_builder_are_dropped() {
    let scene: Scene = {
        let ephemeral_label = String::from("Transient view string");
        let img = Arc::new(ImageData::from_solid(8, 8, Color::rgb(90, 140, 220)));
        let mut builder = SceneBuilder::with_background(Color::rgb(16, 16, 20));
        builder.elevation_shadow(
            Rect::new(20.0, 20.0, 160.0, 60.0),
            CornerRadii::all(12.0),
            2,
            ThemeMode::Dark,
        );
        builder.quad(Quad::new(
            Rect::new(20.0, 20.0, 160.0, 60.0),
            CornerRadii::all(12.0),
            Color::rgb(28, 28, 34),
            Color::rgb(64, 64, 76),
            1.0,
        ));
        builder.focus_ring(
            Rect::new(20.0, 20.0, 160.0, 60.0),
            CornerRadii::all(12.0),
            2.0,
            2.0,
            Color::rgb(96, 165, 250),
        );
        builder.text(TextRun::new(
            ephemeral_label.as_str(),
            Point::new(36.0, 42.0),
            14.0,
            FontWeight::Medium,
            Color::WHITE,
        ));
        builder.image(ImagePrim::new(
            Rect::new(150.0, 36.0, 16.0, 16.0),
            CornerRadii::all(4.0),
            1.0,
            img,
        ));
        // `ephemeral_label`, `img`, and `builder` are all dropped at scope exit.
        builder.finish()
    };

    assert_eq!(scene.commands.len(), 5);
    match &scene.commands[3].primitive {
        Primitive::TextRun(run) => assert_eq!(run.text, "Transient view string"),
        other => panic!("expected TextRun, got {other:?}"),
    }
}

#[test]
fn damage_tracker_computes_inflated_union_and_detects_identical_frames() {
    let build_frame = |box_x: f32, show_overlay: bool, bg: Color| -> Scene {
        let mut b = SceneBuilder::with_background(bg);
        b.shadow(Shadow::elevation(
            Rect::new(box_x, 40.0, 80.0, 50.0),
            CornerRadii::all(10.0),
            2,
            ThemeMode::Dark,
        ));
        b.quad(Quad::filled(
            Rect::new(box_x, 40.0, 80.0, 50.0),
            CornerRadii::all(10.0),
            Color::rgb(40, 44, 52),
        ));
        if show_overlay {
            b.with_layer(LayerId::POPOVER, |b| {
                b.quad(Quad::filled(
                    Rect::new(260.0, 140.0, 90.0, 60.0),
                    CornerRadii::all(8.0),
                    Color::rgb(60, 64, 78),
                ));
            });
        }
        b.finish()
    };

    let bg = Color::rgb(12, 12, 16);
    let f1 = build_frame(20.0, true, bg);
    let f1_copy = build_frame(20.0, true, bg);
    let f2_moved = build_frame(140.0, true, bg);
    let f3_no_overlay = build_frame(140.0, false, bg);
    let f4_new_bg = build_frame(140.0, false, Color::rgb(245, 245, 248));

    // Identical scene -> Damage::None
    assert_eq!(DamageTracker::diff(&f1, &f1_copy), Damage::None);

    // Background change -> Damage::Full
    assert_eq!(
        DamageTracker::diff(&f3_no_overlay, &f4_new_bg),
        Damage::Full
    );

    // Moving shadowed card damages BOTH old shadow extent and new shadow extent,
    // without touching the distant unchanged popover at (260, 140).
    match DamageTracker::diff(&f1, &f2_moved) {
        Damage::Regions(regions) => {
            assert!(!regions.is_empty());
            // Old shadow left edge is 20 - 10 = 10; new shadow right edge is 140 + 80 + 10 = 230.
            let covers_old = regions.iter().any(|r| r.contains(Point::new(10.0, 50.0)));
            let covers_new = regions.iter().any(|r| r.contains(Point::new(230.0, 80.0)));
            let covers_popover = regions.iter().any(|r| r.contains(Point::new(300.0, 170.0)));
            assert!(
                covers_old,
                "damage must cover old shadow bounds: {regions:?}"
            );
            assert!(
                covers_new,
                "damage must cover new shadow bounds: {regions:?}"
            );
            assert!(
                !covers_popover,
                "unchanged distant overlay should not be damaged: {regions:?}"
            );
        }
        other => panic!("expected Damage::Regions, got {other:?}"),
    }

    // Removing overlay damages only the overlay region.
    match DamageTracker::diff(&f2_moved, &f3_no_overlay) {
        Damage::Regions(regions) => {
            assert!(!regions.is_empty());
            assert!(regions.iter().any(|r| r.contains(Point::new(300.0, 170.0))));
            assert!(!regions.iter().any(|r| r.contains(Point::new(160.0, 60.0))));
        }
        other => panic!("expected Damage::Regions, got {other:?}"),
    }

    // Stateful tracker: first frame is Full, repeat is None, invalidate forces Full.
    let mut tracker = DamageTracker::new();
    assert_eq!(tracker.compute(&f1), Damage::Full);
    assert_eq!(tracker.compute(&f1_copy), Damage::None);
    tracker.invalidate_all();
    assert_eq!(tracker.compute(&f1_copy), Damage::Full);
}

#[test]
fn image_data_validates_dimensions_and_byte_length() {
    assert!(ImageData::new(4, 4, vec![0; 4 * 4 * 4]).is_some());
    assert!(ImageData::new(4, 4, vec![0; 10]).is_none());
    assert!(ImageData::new(u32::MAX, u32::MAX, Vec::new()).is_none());
}

#[test]
fn damage_tracker_detects_transform_clip_and_coalesces_fragmented_changes() {
    // Transform-only change on identical local quad.
    let mut b1 = SceneBuilder::with_background(Color::BLACK);
    b1.with_transform(Point::new(10.0, 10.0), |b| {
        b.quad(Quad::filled(
            Rect::new(0.0, 0.0, 40.0, 40.0),
            CornerRadii::ZERO,
            Color::WHITE,
        ));
    });
    let s1 = b1.finish();

    let mut b2 = SceneBuilder::with_background(Color::BLACK);
    b2.with_transform(Point::new(120.0, 10.0), |b| {
        b2_quad(b);
    });
    let s2 = b2.finish();

    match DamageTracker::diff(&s1, &s2) {
        Damage::Regions(regions) => {
            assert!(regions.iter().any(|r| r.contains(Point::new(25.0, 25.0))));
            assert!(regions.iter().any(|r| r.contains(Point::new(135.0, 25.0))));
        }
        other => panic!("expected Regions for transform change, got {other:?}"),
    }

    // Clip-only change on identical quad.
    let mut c1 = SceneBuilder::with_background(Color::BLACK);
    c1.with_clip(Rect::new(0.0, 0.0, 20.0, 20.0), |b| {
        b.quad(Quad::filled(
            Rect::new(0.0, 0.0, 60.0, 60.0),
            CornerRadii::ZERO,
            Color::WHITE,
        ));
    });
    let sc1 = c1.finish();

    let mut c2 = SceneBuilder::with_background(Color::BLACK);
    c2.with_clip(Rect::new(0.0, 0.0, 50.0, 50.0), |b| {
        b.quad(Quad::filled(
            Rect::new(0.0, 0.0, 60.0, 60.0),
            CornerRadii::ZERO,
            Color::WHITE,
        ));
    });
    let sc2 = c2.finish();
    assert!(matches!(
        DamageTracker::diff(&sc1, &sc2),
        Damage::Regions(_)
    ));

    // Many disjoint edits coalesce cleanly into bounded damage regions.
    let mut many_a = SceneBuilder::with_background(Color::BLACK);
    let mut many_b = SceneBuilder::with_background(Color::BLACK);
    for i in 0..50 {
        let x = (i as f32) * 20.0;
        many_a.quad(Quad::filled(
            Rect::new(x, 0.0, 8.0, 8.0),
            CornerRadii::ZERO,
            Color::WHITE,
        ));
        many_b.quad(Quad::filled(
            Rect::new(x, 0.0, 8.0, 8.0),
            CornerRadii::ZERO,
            Color::rgb(200, 100, 50),
        ));
    }
    match DamageTracker::diff(&many_a.finish(), &many_b.finish()) {
        Damage::Regions(regions) => {
            assert!(regions.len() <= 32, "damage regions must remain bounded");
        }
        other => panic!("expected bounded Damage::Regions, got {other:?}"),
    }
}

fn b2_quad(b: &mut SceneBuilder) {
    b.quad(Quad::filled(
        Rect::new(0.0, 0.0, 40.0, 40.0),
        CornerRadii::ZERO,
        Color::WHITE,
    ));
}

#[test]
fn fragmented_damage_work_is_bounded_and_redraw_is_exact() {
    use rusty_gui::renderer::{CpuRenderer, CpuSurface, Renderer};
    for n in [32usize, 33, 1000, 10000] {
        let empty = SceneBuilder::new().finish();
        let mut b = SceneBuilder::new();
        for i in 0..n {
            b.quad(Quad::filled(
                Rect::new((i % 100 * 8) as f32, (i / 100 * 8) as f32, 1., 1.),
                CornerRadii::ZERO,
                Color::WHITE,
            ));
        }
        let scene = b.finish();
        let (damage, comparisons) = DamageTracker::diff_with_comparisons(&empty, &scene);
        // At most once past every region to find the nearest, and once more after joining it.
        assert!(comparisons <= n * 64, "{comparisons} for {n}");
        let Damage::Regions(ref rs) = damage else {
            panic!("expected bounded damage")
        };
        assert!(!rs.is_empty() && rs.len() <= 32);
        for cmd in &scene.commands {
            assert!(
                rs.iter()
                    .any(|r| r.intersection(&cmd.bounds) == Some(cmd.bounds))
            );
        }
        let mut cpu = CpuRenderer::new();
        let mut full = CpuSurface::new(820, 820, 1.);
        let mut partial = full.clone();
        cpu.render(&mut full, &scene, &Damage::Full).unwrap();
        cpu.render(&mut partial, &scene, &damage).unwrap();
        assert!(full.pixmap.data == partial.pixmap.data);
    }
}

/// Three columns of text lines, a header above and a footer below each.
fn columns(lines: [usize; 3]) -> Scene {
    let mut b = SceneBuilder::with_background(Color::BLACK);
    for (column, lines) in lines.into_iter().enumerate() {
        let x = column as f32 * 300.0;
        for (y, height) in std::iter::once((0.0, 30.0))
            .chain((0..lines).map(|line| (40.0 + line as f32 * 20.0, 10.0)))
            .chain(std::iter::once((560.0, 30.0)))
        {
            b.quad(Quad::filled(
                Rect::new(x, y, 280.0, height),
                CornerRadii::ZERO,
                Color::rgb(80 + column as u8 * 40, y as u8, 90),
            ));
        }
    }
    b.finish()
}

fn painted(damage: &Damage) -> f32 {
    match damage {
        Damage::None => 0.0,
        Damage::Full => f32::INFINITY,
        Damage::Regions(regions) => regions.iter().map(|r| r.width * r.height).sum(),
    }
}

#[test]
fn a_line_added_in_two_columns_at_once_paints_only_these_lines() {
    use rusty_gui::renderer::{CpuRenderer, CpuSurface, Renderer};
    let before = columns([10, 12, 8]);
    for lines in [[11, 12, 9], [11, 11, 8], [12, 13, 7], [9, 12, 10]] {
        let after = columns(lines);
        let damage = DamageTracker::diff(&before, &after);
        // At most five lines came or went, each 280 by 10 and its soft edge.
        assert!(
            painted(&damage) <= 5.0 * 284.0 * 24.0,
            "{lines:?}: {damage:?}"
        );
        let mut cpu = CpuRenderer::new();
        let mut partial = CpuSurface::new(900, 600, 1.);
        let mut full = partial.clone();
        cpu.render(&mut partial, &before, &Damage::Full).unwrap();
        cpu.render(&mut partial, &after, &damage).unwrap();
        cpu.render(&mut full, &after, &Damage::Full).unwrap();
        assert!(full.pixmap.data == partial.pixmap.data, "{lines:?}");
    }
}

#[test]
fn what_changes_its_order_or_returns_twice_is_painted_again() {
    use rusty_gui::renderer::{CpuRenderer, CpuSurface, Renderer};
    let scene = |shades: &[u8]| {
        let mut b = SceneBuilder::with_background(Color::BLACK);
        for &shade in shades {
            // Shades overlap, and each but the first two has a place of its own.
            let x = f32::from(shade / 2) * 15.0;
            b.quad(Quad::filled(
                Rect::new(x, 5.0, 40.0, 40.0),
                CornerRadii::ZERO,
                Color::rgb(shade * 40, 255 - shade * 40, 90),
            ));
        }
        b.finish()
    };
    let lists: [&[u8]; 7] = [
        &[0, 1, 2, 3, 4],
        &[1, 0, 2, 3, 4],
        &[4, 3, 2, 1, 0],
        &[0, 0, 1, 2, 2],
        &[2, 0, 4, 0, 1],
        &[3],
        &[],
    ];
    let mut cpu = CpuRenderer::new();
    for before in lists {
        for after in lists {
            let (old, new) = (scene(before), scene(after));
            let mut partial = CpuSurface::new(120, 60, 1.);
            let mut full = partial.clone();
            cpu.render(&mut partial, &old, &Damage::Full).unwrap();
            cpu.render(&mut partial, &new, &DamageTracker::diff(&old, &new))
                .unwrap();
            cpu.render(&mut full, &new, &Damage::Full).unwrap();
            assert!(
                full.pixmap.data == partial.pixmap.data,
                "{before:?} to {after:?}"
            );
        }
    }
}

#[test]
fn many_small_changes_far_apart_do_not_paint_what_lies_between() {
    let scene = |shade: u8| {
        let mut b = SceneBuilder::with_background(Color::BLACK);
        for i in 0..60 {
            let x = if i % 2 == 0 { 0.0 } else { 1900.0 };
            b.quad(Quad::filled(
                Rect::new(x, i as f32 * 10.0, 100.0, 3.0),
                CornerRadii::ZERO,
                Color::rgb(shade, 90, 90),
            ));
        }
        b.finish()
    };
    let damage = DamageTracker::diff(&scene(10), &scene(20));
    assert!(painted(&damage) <= 2.0 * 104.0 * 610.0, "{damage:?}");
}
