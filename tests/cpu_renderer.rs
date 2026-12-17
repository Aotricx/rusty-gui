//! Behavior and pixel-exactness tests for `Renderer` and tiled damage-tracked `CpuRenderer`.

use std::sync::Arc;

use rusty_gui::renderer::{CpuRenderer, CpuSurface, PhysicalSize, Renderer};
use rusty_gui::scene::{
    CirclePrim, Damage, DamageTracker, ImageData, ImagePrim, LinePrim, Quad, Scene, SceneBuilder,
    Shadow, TextRun,
};
use rusty_gui::{Color, CornerRadii, FontWeight, LayerId, Pixmap, Point, Rect, RenderError, Theme};

fn build_complex_scene(theme: &Theme, card_offset: Point, show_popover: bool) -> Scene {
    let p = &theme.palette;
    let mut b = SceneBuilder::with_background(p.bg);

    // Static background panel spanning multiple 64x64 tiles.
    let panel = Rect::new(16.0, 16.0, 288.0, 188.0);
    let panel_r = CornerRadii::all(theme.radii.xl);
    b.elevation_shadow(panel, panel_r, 1, theme.mode);
    b.quad(Quad::new(panel, panel_r, p.surface, p.border, 1.0));

    // Moving shadowed card with focus ring and text.
    b.with_transform(card_offset, |b| {
        let card = Rect::new(28.0, 32.0, 132.0, 76.0);
        let card_r = CornerRadii::all(theme.radii.lg);
        b.elevation_shadow(card, card_r, 3, theme.mode);
        b.quad(Quad::new(
            card,
            card_r,
            p.surface_raised,
            p.border_strong,
            1.0,
        ));
        b.focus_ring(card, card_r, theme.focus_width, theme.focus_offset, p.focus);
        b.text(TextRun::new(
            "Tile Parity",
            Point::new(card.x + 12.0, card.y + 14.0),
            theme.type_scale.copy,
            FontWeight::SemiBold,
            p.text,
        ));
        b.line(LinePrim::new(
            Point::new(card.x + 12.0, card.y + 52.0),
            Point::new(card.right() - 12.0, card.y + 62.0),
            2.0,
            p.accent,
        ));
        b.circle(CirclePrim::new(
            Point::new(card.right() - 20.0, card.y + 22.0),
            6.0,
            p.accent,
        ));
    });

    // Clipped nested region crossing tile boundaries.
    b.with_clip(Rect::new(40.0, 128.0, 140.0, 56.0), |b| {
        b.quad(Quad::new(
            Rect::new(24.0, 118.0, 190.0, 80.0),
            CornerRadii::all(theme.radii.md),
            p.accent.with_alpha(0.35),
            p.accent,
            2.0,
        ));
        b.text(TextRun::new(
            "Clipped text crossing tile boundary at x=64 and x=128",
            Point::new(48.0, 146.0),
            theme.type_scale.label,
            FontWeight::Medium,
            p.text,
        ));
    });

    // Optional floating popover overlay.
    if show_popover {
        b.with_layer(LayerId::POPOVER, |b| {
            let pop = Rect::new(150.0, 74.0, 136.0, 92.0);
            let pop_r = CornerRadii::all(theme.radii.lg);
            b.elevation_shadow(pop, pop_r, 3, theme.mode);
            b.quad(Quad::new(
                pop,
                pop_r,
                p.surface_overlay,
                p.border_strong,
                1.0,
            ));
            b.text(TextRun::new(
                "Popover Layer",
                Point::new(pop.x + 12.0, pop.y + 16.0),
                theme.type_scale.copy,
                FontWeight::Medium,
                p.text,
            ));
        });
    }

    b.finish()
}

#[test]
fn cpu_renderer_matches_direct_paint_canvas_byte_for_byte() {
    let theme = Theme::default_dark();
    let p = &theme.palette;
    let w = 240_u32;
    let h = 160_u32;
    let scale = 2.0_f32;

    // 1. Render directly via legacy `paint::Canvas`.
    let mut direct = Pixmap::new(w, h, scale);
    {
        let mut c = direct.canvas();
        c.clear(p.bg);
        let card = Rect::new(24.0, 20.0, 192.0, 116.0);
        let card_r = CornerRadii::all(theme.radii.xl);
        c.draw_elevation_shadow(card, card_r, 2, theme.mode);
        c.fill_rounded_rect(card, card_r, p.surface);
        c.stroke_rounded_rect(card, card_r, 1.0, p.border);
        c.draw_focus_ring(
            Rect::new(40.0, 36.0, 120.0, 36.0),
            CornerRadii::all(theme.radii.md),
            theme.focus_width,
            theme.focus_offset,
            p.focus,
        );
        c.fill_rounded_rect(
            Rect::new(40.0, 36.0, 120.0, 36.0),
            CornerRadii::all(theme.radii.md),
            p.surface_control,
        );
        c.push_clip(Rect::new(48.0, 40.0, 104.0, 28.0));
        c.draw_text(
            "Direct Canvas Match",
            Point::new(50.0, 46.0),
            theme.type_scale.copy,
            FontWeight::Medium,
            p.text,
        );
        c.pop_clip();
        c.draw_line(
            Point::new(40.0, 96.0),
            Point::new(196.0, 112.0),
            2.5,
            p.accent,
        );
        c.fill_circle(Point::new(186.0, 54.0), 10.0, p.accent.with_alpha(0.75));
    }

    // 2. Render identical commands through `Scene` + `CpuRenderer`.
    let mut b = SceneBuilder::with_background(p.bg);
    let card = Rect::new(24.0, 20.0, 192.0, 116.0);
    let card_r = CornerRadii::all(theme.radii.xl);
    b.elevation_shadow(card, card_r, 2, theme.mode);
    b.quad(Quad::new(card, card_r, p.surface, p.border, 1.0));
    b.focus_ring(
        Rect::new(40.0, 36.0, 120.0, 36.0),
        CornerRadii::all(theme.radii.md),
        theme.focus_width,
        theme.focus_offset,
        p.focus,
    );
    b.quad(Quad::filled(
        Rect::new(40.0, 36.0, 120.0, 36.0),
        CornerRadii::all(theme.radii.md),
        p.surface_control,
    ));
    b.with_clip(Rect::new(48.0, 40.0, 104.0, 28.0), |b| {
        b.text(TextRun::new(
            "Direct Canvas Match",
            Point::new(50.0, 46.0),
            theme.type_scale.copy,
            FontWeight::Medium,
            p.text,
        ));
    });
    b.line(LinePrim::new(
        Point::new(40.0, 96.0),
        Point::new(196.0, 112.0),
        2.5,
        p.accent,
    ));
    b.circle(CirclePrim::new(
        Point::new(186.0, 54.0),
        10.0,
        p.accent.with_alpha(0.75),
    ));
    let scene = b.finish();

    let mut renderer = CpuRenderer::new();
    let mut surface = CpuSurface::new(w, h, scale);
    let stats = renderer
        .render(&mut surface, &scene, &Damage::Full)
        .expect("render succeeds");
    renderer.present(&mut surface).expect("present succeeds");

    assert_eq!(surface.pixmap.width, direct.width);
    assert_eq!(surface.pixmap.height, direct.height);
    assert_eq!(
        surface.pixmap.data, direct.data,
        "CpuRenderer tiled output must match direct paint::Canvas byte-for-byte"
    );
    assert_eq!(stats.commands_total, scene.commands.len());
    assert_eq!(stats.commands_drawn, scene.commands.len());
    assert_eq!(stats.commands_culled, 0);
    assert!(
        stats.dirty_tiles > 1,
        "surface should span multiple 64x64 tiles"
    );
    assert_eq!(stats.dirty_tiles, stats.total_tiles);
}

#[test]
fn dirty_region_replay_matches_full_redraw_byte_for_byte_across_scales() {
    let theme = Theme::default_light();

    for &scale in &[1.0_f32, 1.5, 2.0, 3.0] {
        let mut renderer = CpuRenderer::new();
        let mut incremental = CpuSurface::new(320, 220, scale);
        let mut reference = CpuSurface::new(320, 220, scale);
        let mut tracker = DamageTracker::new();

        // Sequence: initial render -> move shadowed card -> remove overlay -> restore overlay -> move back.
        let frames = [
            build_complex_scene(&theme, Point::ZERO, true),
            build_complex_scene(&theme, Point::new(88.0, 34.0), true),
            build_complex_scene(&theme, Point::new(88.0, 34.0), false),
            build_complex_scene(&theme, Point::new(12.0, 62.0), true),
            build_complex_scene(&theme, Point::new(12.0, 62.0), true), // identical frame -> Damage::None
        ];

        for (idx, frame) in frames.iter().enumerate() {
            let damage = tracker.compute(frame);
            if idx == 4 {
                assert_eq!(damage, Damage::None);
            } else if idx > 0 {
                assert!(
                    matches!(damage, Damage::Regions(_)),
                    "frame {idx} at scale {scale} expected partial regions, got {damage:?}"
                );
            }

            let inc_stats = renderer
                .render(&mut incremental, frame, &damage)
                .expect("incremental render succeeds");
            renderer
                .render(&mut reference, frame, &Damage::Full)
                .expect("full render succeeds");

            assert_eq!(
                incremental.pixmap.data, reference.pixmap.data,
                "dirty replay diverged from full redraw on frame {idx} at scale {scale}"
            );

            if idx == 4 {
                assert_eq!(inc_stats.dirty_tiles, 0);
                assert_eq!(inc_stats.commands_drawn, 0);
                assert_eq!(inc_stats.commands_culled, frame.commands.len());
            } else if idx == 2 {
                // Removing the popover should touch fewer than all tiles!
                assert!(
                    inc_stats.dirty_tiles < inc_stats.total_tiles,
                    "partial damage should avoid redrawing all {} tiles (redrew {})",
                    inc_stats.total_tiles,
                    inc_stats.dirty_tiles
                );
            }
        }
    }
}

#[test]
fn damage_none_performs_zero_rasterization_and_preserves_surface() {
    let mut renderer = CpuRenderer::new();
    let mut surface = CpuSurface::new(128, 128, 1.0);
    // Write a sentinel pattern into the surface.
    surface.pixmap.data.fill(0x5A);
    let before = surface.pixmap.data.clone();

    let mut b = SceneBuilder::with_background(Color::rgb(200, 10, 10));
    b.quad(Quad::filled(
        Rect::new(0.0, 0.0, 128.0, 128.0),
        CornerRadii::ZERO,
        Color::WHITE,
    ));
    let scene = b.finish();

    let stats = renderer
        .render(&mut surface, &scene, &Damage::None)
        .expect("render succeeds");

    assert_eq!(stats.dirty_tiles, 0);
    assert_eq!(stats.commands_drawn, 0);
    assert_eq!(stats.commands_culled, 1);
    assert_eq!(
        surface.pixmap.data, before,
        "Damage::None must not touch pixels"
    );
}

#[test]
fn tile_boundaries_are_completely_invisible_for_all_primitives() {
    // Draw translucent quads, custom shadows, lines, circles, text, and rounded images
    // directly across the 64px tile seams, and compare tiled (64px) vs single-tile (1024px).
    let mut img_rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16_u8 {
        for x in 0..16_u8 {
            img_rgba.extend_from_slice(&[x * 16, y * 16, 180, 220]);
        }
    }
    let image = Arc::new(ImageData::new(16, 16, img_rgba).expect("valid image"));

    let mut b = SceneBuilder::with_background(Color::rgb(18, 20, 26));
    // Custom shadow spanning x=64 and y=64 seam.
    b.shadow(Shadow::custom(
        Rect::new(32.0, 32.0, 80.0, 80.0),
        CornerRadii::all(14.0),
        Point::new(4.0, 6.0),
        12.0,
        2.0,
        Color::rgba(0, 0, 0, 90),
    ));
    // Translucent quad spanning x=64 and y=64 seam.
    b.quad(Quad::new(
        Rect::new(32.0, 32.0, 80.0, 80.0),
        CornerRadii::all(14.0),
        Color::rgba(80, 140, 240, 130),
        Color::rgba(255, 255, 255, 160),
        2.0,
    ));
    // Image spanning x=64 and y=64 seam.
    b.image(ImagePrim::new(
        Rect::new(48.0, 48.0, 40.0, 40.0),
        CornerRadii::all(8.0),
        0.85,
        image,
    ));
    // Diagonal line crossing seams.
    b.line(LinePrim::new(
        Point::new(10.0, 10.0),
        Point::new(150.0, 150.0),
        3.0,
        Color::rgba(255, 200, 80, 180),
    ));
    // Translucent circle centered directly on seam intersection (64, 64).
    b.circle(CirclePrim::new(
        Point::new(64.0, 64.0),
        24.0,
        Color::rgba(240, 90, 140, 120),
    ));
    // Text crossing x=64 seam.
    b.text(TextRun::new(
        "Seam-free tiled rendering!",
        Point::new(20.0, 56.0),
        16.0,
        FontWeight::SemiBold,
        Color::WHITE,
    ));
    let scene = b.finish();

    let mut tiled = CpuRenderer::with_tile_size(64);
    let mut single_tile = CpuRenderer::with_tile_size(1024);

    for &scale in &[1.0_f32, 2.0] {
        let mut s_tiled = CpuSurface::new(160, 160, scale);
        let mut s_single = CpuSurface::new(160, 160, scale);

        let st_tiled = tiled
            .render(&mut s_tiled, &scene, &Damage::Full)
            .expect("tiled render");
        let st_single = single_tile
            .render(&mut s_single, &scene, &Damage::Full)
            .expect("single-tile render");

        assert!(st_tiled.total_tiles >= 9);
        assert_eq!(st_single.total_tiles, 1);
        assert_eq!(
            s_tiled.pixmap.data, s_single.pixmap.data,
            "tile seams must be 100% invisible at scale {scale}"
        );
    }
}

#[test]
fn renderer_resize_and_capabilities_contract() {
    let mut renderer = CpuRenderer::new();
    let caps = renderer.capabilities();
    assert_eq!(caps.name, "cpu");
    assert!(caps.partial_damage);
    assert!(!caps.hardware_accelerated);
    assert!(caps.max_texture_size >= 4096);

    let mut surface = CpuSurface::new(64, 64, 1.0);
    assert_eq!(
        renderer.resize(&mut surface, PhysicalSize::new(0, 64), 1.0),
        Err(RenderError::InvalidSurfaceSize)
    );
    assert_eq!(
        renderer.resize(&mut surface, PhysicalSize::new(64, 0), 1.0),
        Err(RenderError::InvalidSurfaceSize)
    );
    assert_eq!(
        renderer.resize(&mut surface, PhysicalSize::new(64, 64), 0.0),
        Err(RenderError::InvalidSurfaceSize)
    );

    renderer
        .resize(&mut surface, PhysicalSize::new(320, 192), 2.0)
        .expect("valid resize");
    assert_eq!(surface.pixmap.width, 320);
    assert_eq!(surface.pixmap.height, 192);
    assert_eq!(surface.pixmap.scale_factor, 2.0);
    assert_eq!(surface.pixmap.data.len(), 320 * 192 * 4);
}

#[test]
fn empty_scene_and_culled_commands_render_safely() {
    let mut renderer = CpuRenderer::new();
    let mut surface = CpuSurface::new(128, 128, 1.0);
    let bg = Color::rgb(22, 26, 34);

    let empty = SceneBuilder::with_background(bg).finish();
    let stats = renderer
        .render(&mut surface, &empty, &Damage::Full)
        .expect("empty scene renders");
    assert_eq!(stats.commands_total, 0);
    assert_eq!(stats.commands_drawn, 0);
    assert_eq!(stats.commands_culled, 0);
    assert_eq!(surface.pixmap.pixel(0, 0), bg);
    assert_eq!(surface.pixmap.pixel(127, 127), bg);

    // Offscreen + zero-area + fully clipped commands should all be culled cleanly.
    let mut b = SceneBuilder::with_background(bg);
    b.quad(Quad::filled(Rect::ZERO, CornerRadii::ZERO, Color::WHITE));
    b.quad(Quad::filled(
        Rect::new(500.0, 500.0, 40.0, 40.0),
        CornerRadii::ZERO,
        Color::WHITE,
    ));
    b.with_clip(Rect::new(0.0, 0.0, 20.0, 20.0), |b| {
        b.quad(Quad::filled(
            Rect::new(40.0, 40.0, 40.0, 40.0),
            CornerRadii::ZERO,
            Color::WHITE,
        ));
    });
    let culled_scene = b.finish();
    let stats = renderer
        .render(&mut surface, &culled_scene, &Damage::Full)
        .expect("culled scene renders");
    assert_eq!(stats.commands_total, 3);
    assert_eq!(stats.commands_drawn, 0);
    assert_eq!(stats.commands_culled, 3);
    assert_eq!(surface.pixmap.pixel(50, 50), bg);

    // Empty / offscreen Damage::Regions performs zero tile clears.
    let stats_offscreen = renderer
        .render(
            &mut surface,
            &culled_scene,
            &Damage::Regions(vec![Rect::ZERO, Rect::new(400.0, 400.0, 20.0, 20.0)]),
        )
        .expect("offscreen damage renders");
    assert_eq!(stats_offscreen.dirty_tiles, 0);
}

#[test]
fn moving_custom_shadow_and_text_leaves_zero_residue() {
    let build = |x: f32| -> Scene {
        let mut b = SceneBuilder::with_background(Color::rgb(244, 246, 250));
        b.shadow(Shadow::custom(
            Rect::new(x, 36.0, 96.0, 52.0),
            CornerRadii::all(12.0),
            Point::new(6.0, 8.0),
            14.0,
            2.0,
            Color::rgba(0, 0, 0, 72),
        ));
        b.quad(Quad::new(
            Rect::new(x, 36.0, 96.0, 52.0),
            CornerRadii::all(12.0),
            Color::WHITE,
            Color::rgb(200, 206, 218),
            1.0,
        ));
        b.text(TextRun::new(
            "Moving Shadow",
            Point::new(x + 10.0, 52.0),
            13.0,
            FontWeight::SemiBold,
            Color::rgb(24, 28, 36),
        ));
        b.finish()
    };

    let mut renderer = CpuRenderer::new();
    let mut tracker = DamageTracker::new();
    let mut inc = CpuSurface::new(280, 140, 2.0);
    let mut full = CpuSurface::new(280, 140, 2.0);

    for &x in &[20.0_f32, 132.0, 56.0] {
        let scene = build(x);
        let dmg = tracker.compute(&scene);
        renderer.render(&mut inc, &scene, &dmg).expect("inc");
        renderer
            .render(&mut full, &scene, &Damage::Full)
            .expect("full");
        assert_eq!(
            inc.pixmap.data, full.pixmap.data,
            "moving custom shadow+text left residue at x={x}"
        );
    }
}
