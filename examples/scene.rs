//! Primitive gallery showcasing decoupled `Scene`, `SceneBuilder`, batching, and tiled `CpuRenderer`.
//!
//! - Headless 2x PNG snapshot (Dark):
//!   `./scripts/dev.sh snapshot scene -- --snapshot .private/evidence/scene-dark.png`
//! - Headless 2x PNG snapshot (Light):
//!   `./scripts/dev.sh snapshot scene -- --snapshot .private/evidence/scene-light.png --light`
//! - Local macOS interactive window:
//!   `./scripts/dev.sh preview scene`

use std::env;
use std::process;
use std::sync::Arc;

use rusty_gui::font;
use rusty_gui::png;
use rusty_gui::renderer::{CpuRenderer, CpuSurface, Renderer};
use rusty_gui::scene::{
    CirclePrim, Damage, ImageData, ImagePrim, LinePrim, Quad, Scene, SceneBuilder, Shadow, TextRun,
};
use rusty_gui::{
    Canvas, Color, Constraints, CornerRadii, Event, EventResponse, FontWeight, Insets, LayerId,
    LayoutNode, Oklch, Point, Rect, Size, Theme, ThemeMode, UiContext, Widget, WidgetId,
    WidgetRole, WindowConfig, run_window,
};

const LOGICAL_WIDTH: u32 = 920;
const LOGICAL_HEIGHT: u32 = 608;

/// Generates a calm, smooth OKLCH gradient texture derived from the active theme mode and accent hue.
fn build_procedural_image(theme: &Theme) -> Arc<ImageData> {
    let w = 64_u32;
    let h = 64_u32;
    let accent_oklch = theme.palette.accent.to_oklch();
    let base_hue = accent_oklch.h;
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);

    for y in 0..h {
        let v = (y as f32) / ((h - 1) as f32);
        for x in 0..w {
            let u = (x as f32) / ((w - 1) as f32);
            let lightness = match theme.mode {
                ThemeMode::Dark => 0.28 + 0.36 * (1.0 - v) + 0.12 * u,
                ThemeMode::Light => 0.50 + 0.30 * (1.0 - v) + 0.08 * u,
            };
            let chroma = 0.06 + 0.12 * (1.0 - (u - 0.5).abs() * 1.4).max(0.0);
            let hue = base_hue + (u - 0.5) * 48.0 + (v - 0.5) * 20.0;
            let c = Color::from_oklch(Oklch::new(lightness, chroma, hue));
            rgba.push(c.r);
            rgba.push(c.g);
            rgba.push(c.b);
            rgba.push(255);
        }
    }

    Arc::new(
        ImageData::new(w, h, rgba)
            .unwrap_or_else(|| ImageData::from_solid(w, h, theme.palette.accent)),
    )
}

pub(crate) fn build_gallery_scene(theme: &Theme, viewport: Size) -> Scene {
    let p = &theme.palette;
    let s = &theme.spacing;
    let r = &theme.radii;
    let ts = &theme.type_scale;

    let mut b = SceneBuilder::with_background(p.bg);
    let margin = s.s6;
    let content_w = (viewport.width - margin * 2.0).max(320.0);

    // -------------------------------------------------------------------------
    // Header
    // -------------------------------------------------------------------------
    let header_y = margin;
    b.text(TextRun::new(
        "Scene & Tiled CPU Renderer",
        Point::new(margin, header_y),
        ts.heading,
        FontWeight::SemiBold,
        p.text,
    ));
    b.text(TextRun::new(
        "Backend-independent draw commands, nested clips, transforms, and 64x64 damage tiles",
        Point::new(margin, header_y + 30.0),
        ts.copy,
        FontWeight::Regular,
        p.muted,
    ));

    let badge_label = "64x64 Tiled CPU";
    let badge_text = font::measure_text(badge_label, ts.label, FontWeight::Medium);
    let badge_w = badge_text.width + s.s4 * 2.0;
    let badge_h = theme.control_heights.sm;
    let badge_rect = Rect::new(
        margin + content_w - badge_w,
        header_y + 4.0,
        badge_w,
        badge_h,
    );
    b.quad(Quad::filled(badge_rect, CornerRadii::all(r.pill), p.accent));
    b.text(TextRun::new(
        badge_label,
        Point::new(
            badge_rect.x + (badge_rect.width - badge_text.width) * 0.5,
            badge_rect.y + (badge_rect.height - badge_text.height) * 0.5,
        ),
        ts.label,
        FontWeight::Medium,
        p.accent_text,
    ));

    // -------------------------------------------------------------------------
    // 2x2 Gallery Grid
    // -------------------------------------------------------------------------
    let grid_y = header_y + 52.0 + s.s5;
    let gap = s.s4;
    let col_w = (content_w - gap) * 0.5;
    let row_h = ((viewport.height - grid_y - margin - gap) * 0.5).max(180.0);

    let card_tl = Rect::new(margin, grid_y, col_w, row_h);
    let card_tr = Rect::new(margin + col_w + gap, grid_y, col_w, row_h);
    let card_bl = Rect::new(margin, grid_y + row_h + gap, col_w, row_h);
    let card_br = Rect::new(margin + col_w + gap, grid_y + row_h + gap, col_w, row_h);

    let card_r = CornerRadii::all(r.xl);
    let card_pad = Insets::all(s.s5);

    // Helper closure drawing a calm gallery card shell and title.
    let draw_card_shell = |b: &mut SceneBuilder, bounds: Rect, title: &str, subtitle: &str| {
        b.elevation_shadow(bounds, card_r, 1, theme.mode);
        b.quad(Quad::new(bounds, card_r, p.surface, p.border, 1.0));
        let inner = bounds.inset(card_pad);
        b.text(TextRun::new(
            title,
            Point::new(inner.x, inner.y),
            ts.copy_lg,
            FontWeight::SemiBold,
            p.text,
        ));
        b.text(TextRun::new(
            subtitle,
            Point::new(inner.x, inner.y + 24.0),
            ts.label,
            FontWeight::Regular,
            p.muted,
        ));
        Rect::new(
            inner.x,
            inner.y + 52.0,
            inner.width,
            (inner.height - 52.0).max(0.0),
        )
    };

    // =========================================================================
    // Card 1 (Top-Left): Surfaces, Elevation Shadows, Nested Radii & Focus Ring
    // =========================================================================
    let body_tl = draw_card_shell(
        &mut b,
        card_tl,
        "Surfaces, Elevation & Focus",
        "Concentric nested radii, layered shadows, and 2px focus ring",
    );
    let tile_gap = s.s3;
    let tile_w = (body_tl.width - tile_gap * 2.0) / 3.0;
    let tile_h = (body_tl.height - s.s3).min(116.0);
    let tile_y = body_tl.y + (body_tl.height - tile_h) * 0.5;
    let sub_r = CornerRadii::all(r.lg);
    let inner_inset = s.s2;
    let nested_r = sub_r.inner(inner_inset);

    let levels: [(u8, &str, Color, bool); 3] = [
        (1, "Level 1", p.surface_sunken, false),
        (2, "Focused", p.surface_raised, true),
        (3, "Level 3", p.surface_overlay, false),
    ];

    for (idx, (level, label, fill, focused)) in levels.iter().enumerate() {
        let tx = body_tl.x + (idx as f32) * (tile_w + tile_gap);
        let tr = Rect::new(tx, tile_y, tile_w, tile_h);
        b.elevation_shadow(tr, sub_r, *level, theme.mode);
        b.quad(Quad::new(
            tr,
            sub_r,
            *fill,
            if *focused { p.border_strong } else { p.border },
            1.0,
        ));
        if *focused {
            b.focus_ring(tr, sub_r, theme.focus_width, theme.focus_offset, p.focus);
        }
        // Concentric nested pill inside the top of each elevation tile.
        let chip = Rect::new(
            tr.x + inner_inset,
            tr.y + inner_inset,
            tr.width - inner_inset * 2.0,
            28.0,
        );
        b.quad(Quad::new(
            chip,
            nested_r,
            p.surface_control,
            p.border_subtle,
            1.0,
        ));
        let lbl_sz = font::measure_text(label, ts.label, FontWeight::Medium);
        b.text(TextRun::new(
            *label,
            Point::new(
                chip.x + (chip.width - lbl_sz.width) * 0.5,
                chip.y + (chip.height - lbl_sz.height) * 0.5,
            ),
            ts.label,
            FontWeight::Medium,
            if *focused { p.accent_ink } else { p.text },
        ));

        let meta = match idx {
            0 => "Resting",
            1 => "2px + 2px ring",
            _ => "Overlay",
        };
        let meta_sz = font::measure_text(meta, ts.label, FontWeight::Regular);
        b.text(TextRun::new(
            meta,
            Point::new(
                tr.x + (tr.width - meta_sz.width) * 0.5,
                tr.bottom() - meta_sz.height - s.s3,
            ),
            ts.label,
            FontWeight::Regular,
            p.muted,
        ));
    }

    // =========================================================================
    // Card 2 (Top-Right): Nested Clips & Local Transforms
    // =========================================================================
    let body_tr = draw_card_shell(
        &mut b,
        card_tr,
        "Nested Clips & Transforms",
        "Closure-scoped intersection with local translation",
    );
    let well = Rect::new(body_tr.x, body_tr.y, body_tr.width, body_tr.height - 26.0);
    let well_r = CornerRadii::all(r.lg);
    b.quad(Quad::new(well, well_r, p.surface_sunken, p.border, 1.0));

    let outer_clip = well.inset(Insets::all(s.s2));
    b.quad(Quad::stroked(
        outer_clip,
        CornerRadii::ZERO,
        p.border_strong,
        1.0,
    ));

    // Transform into outer_clip's local origin and clip strictly to it.
    b.with_transform(Point::new(outer_clip.x, outer_clip.y), |b| {
        b.with_clip(
            Rect::new(0.0, 0.0, outer_clip.width, outer_clip.height),
            |b| {
                // Intentionally oversized shapes to prove clean edge clipping.
                b.quad(Quad::new(
                    Rect::new(-18.0, -14.0, 150.0, 130.0),
                    CornerRadii::all(r.lg),
                    p.accent.with_alpha(0.18),
                    p.accent.with_alpha(0.55),
                    1.5,
                ));
                b.line(LinePrim::new(
                    Point::new(-20.0, outer_clip.height + 16.0),
                    Point::new(outer_clip.width + 20.0, -16.0),
                    2.0,
                    p.border_strong,
                ));
                b.circle(CirclePrim::new(
                    Point::new(outer_clip.width - 8.0, 14.0),
                    28.0,
                    p.accent.with_alpha(0.32),
                ));
                b.text(TextRun::new(
                    "Shapes clipped to the outer viewport",
                    Point::new(10.0, 8.0),
                    ts.label,
                    FontWeight::Medium,
                    p.text,
                ));

                // Second nested clip inside the first.
                let nested_box = Rect::new(12.0, 36.0, outer_clip.width - 88.0, 48.0);
                b.quad(Quad::new(
                    nested_box,
                    CornerRadii::ZERO,
                    p.surface,
                    p.border_strong,
                    1.0,
                ));
                b.with_clip(nested_box.inset(Insets::all(2.0)), |b| {
                    b.quad(Quad::filled(
                        Rect::new(nested_box.x - 12.0, nested_box.y + 6.0, 120.0, 56.0),
                        CornerRadii::all(r.md),
                        p.accent.with_alpha(0.22),
                    ));
                    b.text(TextRun::new(
                        "Nested clip inside the viewport",
                        Point::new(nested_box.x + 10.0, nested_box.y + 15.0),
                        ts.label,
                        FontWeight::Regular,
                        p.text,
                    ));
                });
            },
        );
    });

    // Drawn AFTER exiting nested with_clip + with_transform to confirm clean stack restoration.
    b.text(TextRun::new(
        "Unclipped caption restored after nested closures",
        Point::new(body_tr.x, well.bottom() + s.s2),
        ts.label,
        FontWeight::Regular,
        p.muted,
    ));

    // =========================================================================
    // Card 3 (Bottom-Left): Translucent Painter Order & Layer Sorting
    // =========================================================================
    let body_bl = draw_card_shell(
        &mut b,
        card_bl,
        "Painter Order & Z-Layers",
        "Translucent batches + BASE < POPOVER < TOOLTIP",
    );

    let pop_rect = Rect::new(body_bl.x + 152.0, body_bl.y + 30.0, 214.0, 98.0);
    let pop_r = CornerRadii::all(r.lg);
    let tip_label = "Tooltip (Layer 300)";
    let tip_sz = font::measure_text(tip_label, ts.label, FontWeight::Medium);
    let tip_rect = Rect::new(
        body_bl.right() - (tip_sz.width + s.s3 * 2.0),
        body_bl.y + 12.0,
        tip_sz.width + s.s3 * 2.0,
        26.0,
    );

    // Deliberately record TOOLTIP first and POPOVER second to prove LayerId sorting!
    b.with_layer(LayerId::TOOLTIP, |b| {
        b.shadow(Shadow::custom(
            tip_rect,
            CornerRadii::all(r.md),
            Point::new(0.0, 3.0),
            8.0,
            0.0,
            Color::rgba(0, 0, 0, 64),
        ));
        b.quad(Quad::new(
            tip_rect,
            CornerRadii::all(r.md),
            p.surface_raised,
            p.border_strong,
            1.0,
        ));
        b.text(TextRun::new(
            tip_label,
            Point::new(
                tip_rect.x + (tip_rect.width - tip_sz.width) * 0.5,
                tip_rect.y + (tip_rect.height - tip_sz.height) * 0.5,
            ),
            ts.label,
            FontWeight::Medium,
            p.text,
        ));
    });

    b.with_layer(LayerId::POPOVER, |b| {
        b.elevation_shadow(pop_rect, pop_r, 3, theme.mode);
        b.quad(Quad::new(
            pop_rect,
            pop_r,
            p.surface_overlay,
            p.border_strong,
            1.0,
        ));
        b.text(TextRun::new(
            "Popover (Layer 100)",
            Point::new(pop_rect.x + s.s3, pop_rect.y + s.s3),
            ts.label,
            FontWeight::SemiBold,
            p.text,
        ));
        b.text(TextRun::new(
            "Sorted above base translucent",
            Point::new(pop_rect.x + s.s3, pop_rect.y + 36.0),
            ts.label,
            FontWeight::Regular,
            p.muted,
        ));
        b.text(TextRun::new(
            "quads regardless of record order.",
            Point::new(pop_rect.x + s.s3, pop_rect.y + 56.0),
            ts.label,
            FontWeight::Regular,
            p.muted,
        ));
    });

    // Base layer translucent overlapping quads recorded LAST, sorted FIRST!
    let base_a = Rect::new(body_bl.x, body_bl.y + 6.0, 186.0, 82.0);
    let base_b = Rect::new(body_bl.x + 32.0, body_bl.y + 44.0, 196.0, 86.0);
    b.quad(Quad::new(
        base_a,
        CornerRadii::all(r.lg),
        p.surface_raised.with_alpha(0.88),
        p.border,
        1.0,
    ));
    b.text(TextRun::new(
        "Base Quad A",
        Point::new(base_a.x + s.s3, base_a.y + s.s2),
        ts.label,
        FontWeight::Medium,
        p.text,
    ));
    b.quad(Quad::new(
        base_b,
        CornerRadii::all(r.lg),
        p.accent.with_alpha(0.24),
        p.accent.with_alpha(0.65),
        1.5,
    ));
    b.text(TextRun::new(
        "Translucent B",
        Point::new(base_b.x + s.s3, base_b.bottom() - 28.0),
        ts.label,
        FontWeight::Medium,
        p.text,
    ));

    // =========================================================================
    // Card 4 (Bottom-Right): Vector Lines, Circles & Shared RGBA8 Image
    // =========================================================================
    let body_br = draw_card_shell(
        &mut b,
        card_br,
        "Vector Primitives & Image",
        "Anti-aliased lines, circles, and shared Arc<ImageData>",
    );
    let img_col_w = 132.0;
    let chart_rect = Rect::new(
        body_br.x,
        body_br.y,
        body_br.width - img_col_w - s.s4,
        body_br.height,
    );
    b.quad(Quad::new(
        chart_rect,
        CornerRadii::all(r.lg),
        p.surface_sunken,
        p.border_subtle,
        1.0,
    ));

    // Subtle horizontal grid lines inside chart.
    for row in 1..4 {
        let gy = chart_rect.y + chart_rect.height * (row as f32) * 0.25;
        b.line(LinePrim::new(
            Point::new(chart_rect.x + s.s3, gy),
            Point::new(chart_rect.right() - s.s3, gy),
            1.0,
            p.border_subtle,
        ));
    }

    let values = [0.72_f32, 0.56, 0.64, 0.34, 0.44, 0.20];
    let plot_x0 = chart_rect.x + s.s4;
    let plot_w = chart_rect.width - s.s4 * 2.0;
    let plot_y0 = chart_rect.y + s.s4;
    let plot_h = chart_rect.height - s.s4 * 2.0;
    let mut pts = Vec::with_capacity(values.len());
    for (i, &v) in values.iter().enumerate() {
        let t = (i as f32) / ((values.len() - 1) as f32);
        pts.push(Point::new(plot_x0 + t * plot_w, plot_y0 + v * plot_h));
    }
    for pair in pts.windows(2) {
        b.line(LinePrim::new(pair[0], pair[1], 2.25, p.accent));
    }
    for &pt in &pts {
        b.circle(CirclePrim::new(pt, 5.0, p.accent));
        b.circle(CirclePrim::new(pt, 2.2, p.surface));
    }

    // Shared RGBA8 image texture rendered with rounded SDF corners.
    let img_box = Rect::new(
        chart_rect.right() + s.s4,
        body_br.y,
        img_col_w,
        body_br.height - 26.0,
    );
    let img_data = build_procedural_image(theme);
    b.image(ImagePrim::new(
        img_box,
        CornerRadii::all(r.lg),
        1.0,
        img_data,
    ));
    b.quad(Quad::stroked(
        img_box,
        CornerRadii::all(r.lg),
        p.border,
        1.0,
    ));

    let img_lbl = "RGBA8 Texture";
    let img_lbl_sz = font::measure_text(img_lbl, ts.label, FontWeight::Regular);
    b.text(TextRun::new(
        img_lbl,
        Point::new(
            img_box.x + (img_box.width - img_lbl_sz.width) * 0.5,
            img_box.bottom() + s.s2,
        ),
        ts.label,
        FontWeight::Regular,
        p.muted,
    ));

    b.finish()
}

pub(crate) struct SceneGalleryWidget {
    id: WidgetId,
    bounds: Rect,
}

impl SceneGalleryWidget {
    pub(crate) fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
        }
    }
}

impl Widget for SceneGalleryWidget {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn measure(&self, constraints: Constraints, _ctx: &UiContext<'_>) -> Size {
        constraints.constrain(Size::new(LOGICAL_WIDTH as f32, LOGICAL_HEIGHT as f32))
    }

    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let pad = Insets::all(ctx.theme.spacing.s6);
        LayoutNode::new(self.id, "SceneGallery", WidgetRole::Surface, bounds)
            .with_padding(pad)
            .with_content_bounds(bounds.inset(pad))
            .with_interactive(false)
            .with_contrast(ctx.theme.palette.text, ctx.theme.palette.surface, false)
    }

    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let scene = build_gallery_scene(ctx.theme, self.bounds.size());
        CpuRenderer::replay_to_canvas(&scene, canvas);
    }

    fn handle_event(&mut self, _event: &Event, _ctx: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let mode = if args.iter().any(|a| a == "--light") {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    let theme = match mode {
        ThemeMode::Dark => Theme::default_dark(),
        ThemeMode::Light => Theme::default_light(),
    };

    if let Some(pos) = args.iter().position(|a| a == "--snapshot") {
        let Some(out_path) = args.get(pos + 1) else {
            eprintln!("usage: scene --snapshot <output.png> [--light]");
            process::exit(2);
        };

        let viewport = Size::new(LOGICAL_WIDTH as f32, LOGICAL_HEIGHT as f32);
        let scene = build_gallery_scene(&theme, viewport);
        let batches = scene.batches();

        let mut renderer = CpuRenderer::new();
        let mut surface = CpuSurface::new(LOGICAL_WIDTH, LOGICAL_HEIGHT, 2.0);
        let stats = match renderer.render(&mut surface, &scene, &Damage::Full) {
            Ok(stats) => stats,
            Err(err) => {
                eprintln!("failed to render scene: {err}");
                process::exit(1);
            }
        };
        if let Err(err) = renderer.present(&mut surface) {
            eprintln!("failed to present surface: {err}");
            process::exit(1);
        }
        if let Err(err) = png::write_png(out_path, &surface.pixmap) {
            eprintln!("failed to write snapshot: {err}");
            process::exit(1);
        }
        println!(
            "wrote {out_path} (commands: {}, batches: {}, tiles: {}/{}, raster_us: {})",
            stats.commands_total,
            batches.len(),
            stats.dirty_tiles,
            stats.total_tiles,
            stats.raster_us
        );
        return;
    }

    let config = WindowConfig::desktop(
        "rusty-gui scene gallery",
        LOGICAL_WIDTH,
        LOGICAL_HEIGHT,
        theme,
    );
    if let Err(err) = run_window(config, SceneGalleryWidget::new()) {
        eprintln!("{err}");
        process::exit(1);
    }
}

#[test]
fn clipping_demo_keeps_labels_readable() {
    let scene = build_gallery_scene(
        &Theme::default_dark(),
        Size::new(LOGICAL_WIDTH as f32, LOGICAL_HEIGHT as f32),
    );
    for cmd in &scene.commands {
        if let (rusty_gui::scene::Primitive::TextRun(text), Some(clip)) =
            (&cmd.primitive, scene.clip_rect(cmd.clip))
        {
            let end = scene.transform_offset(cmd.transform).x + text.visual_bounds().right();
            assert!(
                end <= clip.right(),
                "{} clipped by {}px",
                text.text,
                end - clip.right()
            );
        }
    }
}
