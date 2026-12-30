//! Canvas origin, pixmap blits, rotation, offscreen layers, backdrop blur, dashed outlines
//! and wrapped text.

use rusty_gui::Transform2D;
use rusty_gui::prelude::*;

const RED: Color = Color::rgb(255, 0, 0);
const BLUE: Color = Color::rgb(0, 0, 255);

fn lit(p: &Pixmap, x: u32, y: u32) -> bool {
    p.pixel(x, y).a > 0
}

#[test]
fn canvas_origin_shifts_drawing_and_clip() {
    let mut p = Pixmap::new(20, 20, 1.0);
    {
        let mut c = p.canvas_at(Point::new(100.0, 50.0));
        assert_eq!(c.current_clip(), Rect::new(100.0, 50.0, 20.0, 20.0));
        c.fill_rect(Rect::new(104.0, 54.0, 4.0, 4.0), RED);
        c.draw_line(Point::new(100.0, 69.5), Point::new(119.0, 69.5), 1.0, RED);
        c.fill_circle(Point::new(115.0, 56.0), 2.0, RED);
        c.draw_text("A", Point::new(101.0, 51.0), 12.0, FontWeight::Regular, RED);
        // Entirely outside the pixmap: must not panic or wrap.
        c.fill_rect(Rect::new(0.0, 0.0, 10.0, 10.0), RED);
    }
    assert_eq!(p.pixel(5, 5), RED);
    assert!(lit(&p, 10, 19));
    assert!(lit(&p, 15, 6));
    assert_eq!(p.pixel(10, 10).a, 0);
}

#[test]
fn identity_blit_copies_pixels_exactly() {
    let mut src = Pixmap::new(8, 8, 2.0);
    src.canvas().fill_rect(Rect::new(1.0, 1.0, 2.0, 2.0), RED);
    let mut dst = Pixmap::new(8, 8, 2.0);
    dst.canvas()
        .draw_pixmap(&src, Rect::new(0.0, 0.0, 8.0, 8.0), 1.0);
    assert_eq!(dst.data, src.data);
}

#[test]
fn blit_opacity_and_translation() {
    let mut src = Pixmap::new(4, 4, 1.0);
    src.canvas().clear(RED);
    let mut dst = Pixmap::new(12, 12, 1.0);
    dst.canvas().clear(Color::rgb(0, 0, 0));
    dst.canvas()
        .draw_pixmap(&src, Rect::new(4.0, 4.0, 4.0, 4.0), 0.5);
    let mixed = dst.pixel(5, 5);
    assert!((i32::from(mixed.r) - 128).abs() <= 2 && mixed.a == 255);
    assert_eq!(dst.pixel(1, 1), Color::rgb(0, 0, 0));
    // Zero or invalid opacity draws nothing.
    let mut none = Pixmap::new(12, 12, 1.0);
    none.canvas()
        .draw_pixmap(&src, Rect::new(0.0, 0.0, 4.0, 4.0), 0.0);
    none.canvas()
        .draw_pixmap(&src, Rect::new(0.0, 0.0, 4.0, 4.0), f32::NAN);
    assert!(none.data.iter().all(|&b| b == 0));
}

#[test]
fn quarter_turn_rotation_about_a_pivot_moves_a_marker() {
    let mut src = Pixmap::new(20, 20, 1.0);
    src.canvas().fill_rect(Rect::new(14.0, 8.0, 6.0, 4.0), RED); // right of center
    let mut dst = Pixmap::new(20, 20, 1.0);
    dst.canvas().draw_pixmap_rotated(
        &src,
        Rect::new(0.0, 0.0, 20.0, 20.0),
        Point::new(10.0, 10.0),
        std::f32::consts::FRAC_PI_2,
        1.0,
    );
    // Clockwise in screen space: right of the pivot moves below it.
    assert!(dst.pixel(10, 16).r > 240 && dst.pixel(10, 16).a > 240);
    assert_eq!(dst.pixel(16, 10).a, 0);
}

#[test]
fn a_solid_picture_turns_the_same_on_the_short_way() {
    // Solid pixels are mixed without their opacity. A hint of it takes the long way.
    let mut src = Pixmap::new(40, 30, 1.0);
    src.canvas().clear(BLUE);
    src.canvas().fill_circle(Point::new(20.0, 15.0), 9.0, RED);
    let turned = |opacity: f32| {
        let mut dst = Pixmap::new(60, 60, 1.0);
        dst.canvas().clear(Color::rgb(255, 255, 255));
        let way = Transform2D::rotate_about(0.4, Point::new(30.0, 30.0));
        dst.canvas()
            .draw_pixmap_transformed(&src, Rect::new(10.0, 15.0, 40.0, 30.0), way, opacity);
        dst.data
    };
    let both = turned(1.0).into_iter().zip(turned(0.99999));
    assert!(both.into_iter().all(|(a, b)| a.abs_diff(b) <= 1));
}

#[test]
fn rotation_antialiases_edges() {
    let mut src = Pixmap::new(24, 24, 2.0);
    src.canvas().clear(BLUE);
    let mut dst = Pixmap::new(48, 48, 2.0);
    dst.canvas().draw_pixmap_rotated(
        &src,
        Rect::new(12.0, 12.0, 24.0, 24.0),
        Point::new(24.0, 24.0),
        0.4,
        1.0,
    );
    let partial = dst
        .data
        .chunks_exact(4)
        .filter(|p| p[3] > 8 && p[3] < 247)
        .count();
    assert!(
        partial > 100,
        "edge pixels should be partially covered, got {partial}"
    );
    assert_eq!(dst.pixel(48, 48), BLUE);
}

#[test]
fn minified_blit_averages_instead_of_aliasing() {
    let mut src = Pixmap::new(64, 64, 1.0);
    for y in 0..64 {
        for x in 0..64 {
            if (x + y) % 2 == 0 {
                src.canvas().fill_rect(
                    Rect::new(x as f32, y as f32, 1.0, 1.0),
                    Color::rgb(255, 255, 255),
                );
            } else {
                src.canvas()
                    .fill_rect(Rect::new(x as f32, y as f32, 1.0, 1.0), Color::rgb(0, 0, 0));
            }
        }
    }
    let mut dst = Pixmap::new(16, 16, 1.0);
    dst.canvas()
        .draw_pixmap(&src, Rect::new(0.0, 0.0, 16.0, 16.0), 1.0);
    let c = dst.pixel(8, 8);
    assert!(
        (100..=156).contains(&c.r),
        "checkerboard should average to gray, got {}",
        c.r
    );
}

#[test]
fn transform_helpers_fix_the_pivot_and_invert() {
    let pivot = Point::new(30.0, 40.0);
    let t = Transform2D::rotate_about(1.0, pivot);
    let q = t.transform_point(pivot);
    assert!((q.x - 30.0).abs() < 1e-3 && (q.y - 40.0).abs() < 1e-3);
    let s = Transform2D::scale_about(2.0, pivot).transform_point(Point::new(31.0, 40.0));
    assert!((s.x - 32.0).abs() < 1e-3);
    let back = t
        .inverted()
        .map(|i| i.transform_point(t.transform_point(Point::new(5.0, 7.0))));
    let back = back.unwrap_or_default();
    assert!((back.x - 5.0).abs() < 1e-3 && (back.y - 7.0).abs() < 1e-3);
    assert!(Transform2D([0.0; 6]).inverted().is_none());
}

#[test]
fn layer_is_composited_as_one_unit() {
    let mut p = Pixmap::new(40, 20, 1.0);
    p.canvas().clear(Color::rgb(0, 0, 0));
    p.canvas()
        .draw_with_opacity(Rect::new(10.0, 5.0, 20.0, 10.0), 0.5, |c| {
            c.fill_rect(Rect::new(10.0, 5.0, 14.0, 10.0), RED);
            c.fill_rect(Rect::new(18.0, 5.0, 12.0, 10.0), RED); // overlaps the first rect
        });
    // Overlap is not double-blended: same value as the non-overlapping part.
    assert_eq!(p.pixel(20, 10).r, p.pixel(12, 10).r);
    assert!((i32::from(p.pixel(12, 10).r) - 128).abs() <= 2);
    assert_eq!(p.pixel(2, 2), Color::rgb(0, 0, 0));
}

#[test]
fn rotated_layer_paints_in_window_coordinates() {
    let mut p = Pixmap::new(60, 60, 1.0);
    p.canvas().draw_rotated(
        Rect::new(30.0, 25.0, 20.0, 10.0),
        Point::new(40.0, 30.0),
        std::f32::consts::FRAC_PI_2,
        1.0,
        |c| c.fill_rect(Rect::new(30.0, 25.0, 20.0, 10.0), RED),
    );
    // A 20x10 bar becomes 10x20 about its center.
    assert!(lit(&p, 40, 21) && lit(&p, 40, 38));
    assert!(!lit(&p, 31, 30) && !lit(&p, 49, 30));
    assert!(render_to_pixmap(Rect::ZERO, 1.0, |_| {}).is_none());
}

#[test]
fn widget_renders_offscreen_without_moving() {
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 2.0,
        compact: false,
        focus_visible: false,
    };
    let mut card = Card::new().with_title("Hello");
    let bounds = Rect::new(200.0, 300.0, 160.0, 80.0);
    card.layout(bounds, &ctx);
    let layer = render_widget(&card, bounds, &ctx, 2.0).map(|p| p.logical_size());
    assert_eq!(layer, Some(Size::new(160.0, 80.0)));
    let direct = render_widget(&card, bounds, &ctx, 2.0).unwrap_or_else(|| Pixmap::new(1, 1, 2.0));
    assert!(direct.data.iter().any(|&b| b != 0));
}

#[test]
fn blur_spreads_energy_without_changing_flat_areas_or_mean() {
    let mut p = Pixmap::new(64, 64, 1.0);
    p.canvas().clear(Color::rgb(0, 0, 0));
    p.canvas()
        .fill_rect(Rect::new(28.0, 28.0, 8.0, 8.0), Color::rgb(255, 255, 255));
    let sum = |p: &Pixmap| p.data.chunks_exact(4).map(|c| u64::from(c[0])).sum::<u64>();
    let before = sum(&p);
    p.blur(8.0);
    let after = sum(&p);
    assert!(p.pixel(32, 32).r < 255 && p.pixel(32, 32).r > 0);
    assert!(p.pixel(26, 32).r > 0, "energy spreads outward");
    assert!(
        ((before as f64 - after as f64) / before as f64).abs() < 0.03,
        "mean preserved"
    );
    assert!(p.data.chunks_exact(4).all(|c| c[3] == 255));

    let mut flat = Pixmap::new(32, 32, 1.0);
    flat.canvas().clear(Color::rgb(40, 80, 120));
    flat.blur(12.0);
    assert!(
        flat.data.chunks_exact(4).all(|c| c == [40, 80, 120, 255]),
        "edges replicate"
    );
}

#[test]
fn blur_region_leaves_outside_untouched_and_is_cheap_for_large_radii() {
    let mut p = Pixmap::new(80, 40, 2.0);
    p.canvas().clear(Color::rgb(0, 0, 0));
    p.canvas()
        .fill_rect(Rect::new(38.0, 0.0, 4.0, 40.0), Color::rgb(255, 255, 255));
    let snapshot = p.clone();
    let t = std::time::Instant::now();
    p.blur_region(Rect::new(0.0, 0.0, 40.0, 40.0), 200.0);
    assert!(t.elapsed().as_secs() < 5);
    for y in 0..p.height {
        for x in 80..p.width {
            assert_eq!(p.pixel(x, y), snapshot.pixel(x, y));
        }
    }
    let mut t0 = Pixmap::new(8, 8, 1.0);
    t0.canvas().fill_rect(Rect::new(3.0, 3.0, 2.0, 2.0), RED);
    let c = t0.clone();
    t0.blur(0.0);
    assert_eq!(t0.data, c.data);
}

#[test]
fn blur_does_not_bleed_color_from_transparent_pixels() {
    let mut p = Pixmap::new(16, 16, 1.0);
    p.canvas().fill_rect(Rect::new(6.0, 6.0, 4.0, 4.0), RED);
    p.blur(6.0);
    for px in p.data.chunks_exact(4).filter(|c| c[3] > 0) {
        assert!(
            px[0] >= 250 && px[1] == 0 && px[2] == 0,
            "hue must stay pure red: {px:?}"
        );
    }
}

#[test]
fn backdrop_blur_is_masked_by_rounded_rect_and_clip() {
    let mut p = Pixmap::new(60, 40, 1.0);
    {
        let mut c = p.canvas();
        c.clear(Color::rgb(0, 0, 0));
        c.fill_rect(Rect::new(28.0, 0.0, 4.0, 40.0), Color::rgb(255, 255, 255));
    }
    let before = p.clone();
    {
        let mut c = p.canvas();
        c.blur_backdrop(
            Rect::new(10.0, 10.0, 40.0, 20.0),
            CornerRadii::all(8.0),
            10.0,
        );
    }
    assert_eq!(p.pixel(2, 2), before.pixel(2, 2));
    assert_eq!(
        p.pixel(30, 2),
        before.pixel(30, 2),
        "outside rect untouched"
    );
    assert_ne!(p.pixel(30, 20), before.pixel(30, 20), "inside blurred");
    assert_eq!(
        p.pixel(10, 10),
        before.pixel(10, 10),
        "rounded corner left alone"
    );
    // Clip restricts the effect.
    let mut q = before.clone();
    {
        let mut c = q.canvas();
        c.push_clip(Rect::new(0.0, 0.0, 30.0, 40.0));
        c.blur_backdrop(Rect::new(10.0, 10.0, 40.0, 20.0), CornerRadii::ZERO, 10.0);
    }
    assert_eq!(q.pixel(40, 20), before.pixel(40, 20));
    assert_ne!(q.pixel(29, 20), before.pixel(29, 20));
    // Frosted draws tint on top.
    let mut f = before.clone();
    f.canvas().draw_frosted(
        Rect::new(10.0, 10.0, 40.0, 20.0),
        CornerRadii::ZERO,
        4.0,
        Color::rgba(255, 0, 0, 255),
    );
    assert_eq!(f.pixel(20, 20), RED);
}

#[test]
fn dashed_outline_has_gaps_dashes_and_closes_evenly() {
    let rect = Rect::new(2.0, 2.0, 96.0, 56.0);
    let mut dashed = Pixmap::new(100, 60, 1.0);
    dashed
        .canvas()
        .stroke_dashed_rounded_rect(rect, CornerRadii::all(10.0), 2.0, RED, 6.0, 6.0);
    let mut solid = Pixmap::new(100, 60, 1.0);
    solid
        .canvas()
        .stroke_rounded_rect(rect, CornerRadii::all(10.0), 2.0, RED);
    let ink = |p: &Pixmap| p.data.chunks_exact(4).filter(|c| c[3] > 127).count();
    let (d, s) = (ink(&dashed), ink(&solid));
    assert!(
        d > s / 4 && d < s * 3 / 4,
        "about half inked: dashed {d} solid {s}"
    );
    // Along the top edge there are both ink and gaps.
    let row: Vec<bool> = (14..86).map(|x| dashed.pixel(x, 3).a > 127).collect();
    assert!(row.iter().any(|&b| b) && row.iter().any(|&b| !b));
    // Nothing is drawn inside or outside the stroke band.
    assert_eq!(dashed.pixel(50, 30).a, 0);
    assert_eq!(dashed.pixel(0, 0).a, 0);
    // gap <= 0 is a solid outline.
    let mut s0 = Pixmap::new(100, 60, 1.0);
    s0.canvas()
        .stroke_dashed_rounded_rect(rect, CornerRadii::all(10.0), 2.0, RED, 6.0, 0.0);
    assert_eq!(s0.data, solid.data);
    // Degenerate input is ignored.
    let mut z = Pixmap::new(10, 10, 1.0);
    z.canvas()
        .stroke_dashed_rounded_rect(Rect::ZERO, CornerRadii::ZERO, 1.0, RED, 4.0, 4.0);
    z.canvas().stroke_dashed_rounded_rect(
        Rect::new(0.0, 0.0, 9.0, 9.0),
        CornerRadii::ZERO,
        1.0,
        RED,
        0.0,
        4.0,
    );
    assert!(z.data.iter().all(|&b| b == 0));
}

#[test]
fn dashed_outline_is_symmetric_and_respects_origin() {
    let rect = Rect::new(1.0, 1.0, 58.0, 38.0);
    let mut a = Pixmap::new(60, 40, 1.0);
    a.canvas()
        .stroke_dashed_rounded_rect(rect, CornerRadii::all(6.0), 1.0, RED, 5.0, 3.0);
    let mut b = Pixmap::new(60, 40, 1.0);
    // The same rect far from the shifted origin draws nothing.
    b.canvas_at(Point::new(300.0, 200.0))
        .stroke_dashed_rounded_rect(rect, CornerRadii::all(6.0), 1.0, RED, 5.0, 3.0);
    assert!(b.data.iter().all(|&v| v == 0));
    let mut shifted = Pixmap::new(60, 40, 1.0);
    shifted
        .canvas_at(Point::new(30.0, 20.0))
        .stroke_dashed_rounded_rect(
            Rect::new(31.0, 21.0, 58.0, 38.0),
            CornerRadii::all(6.0),
            1.0,
            RED,
            5.0,
            3.0,
        );
    assert_eq!(shifted.data, a.data);
}

#[test]
fn wrapped_text_centers_within_its_box() {
    let theme = Theme::default_dark();
    let size = theme.type_scale.copy;
    let text = "A fairly long sentence that must wrap onto several centered lines";
    let m = measure_wrapped(text, size, FontWeight::Regular, 120.0);
    assert!(m.width <= 120.5 && m.height > rusty_gui::font::line_height(size) * 1.5);
    let rect = Rect::new(10.0, 10.0, 120.0, 200.0);
    let mut p = Pixmap::new(140, 220, 1.0);
    let used = p
        .canvas()
        .draw_text_centered(text, rect, size, FontWeight::Regular, RED);
    assert!((used.center().y - rect.center().y).abs() < 1.0);
    assert!(used.width <= rect.width + 0.5);
    let ink_rows: Vec<u32> = (0..p.height)
        .filter(|&y| (0..p.width).any(|x| lit(&p, x, y)))
        .collect();
    let (top, bottom) = (ink_rows[0] as f32, *ink_rows.last().unwrap_or(&0) as f32);
    assert!(top >= used.y - 1.0 && bottom <= used.bottom() + 1.0);
    // Overflow is clipped to the box.
    let mut q = Pixmap::new(140, 220, 1.0);
    q.canvas().draw_text_wrapped(
        text,
        Rect::new(10.0, 10.0, 120.0, 20.0),
        &WrappedText::new(size, FontWeight::Regular, RED),
    );
    assert!((0..q.width).all(|x| (31..q.height).all(|y| !lit(&q, x, y))));
    // Start / End alignment.
    let mut s = Pixmap::new(140, 40, 1.0);
    s.canvas().draw_text_wrapped(
        "Hi",
        Rect::new(10.0, 5.0, 120.0, 30.0),
        &WrappedText::new(size, FontWeight::Regular, RED)
            .with_align(TextAlign::End)
            .with_vertical(VerticalAlign::Bottom),
    );
    assert!((0..100).all(|x| (0..40).all(|y| !lit(&s, x, y))));
    assert!((100..131).any(|x| (0..40).any(|y| lit(&s, x, y))));
}

#[test]
fn new_pixel_apis_ignore_empty_input() {
    let mut p = Pixmap::new(10, 10, 1.0);
    let mut c = p.canvas();
    c.draw_text_centered(
        "",
        Rect::new(0.0, 0.0, 10.0, 10.0),
        12.0,
        FontWeight::Regular,
        RED,
    );
    c.draw_text_wrapped(
        "x",
        Rect::ZERO,
        &WrappedText::new(12.0, FontWeight::Regular, RED),
    );
    c.blur_backdrop(Rect::ZERO, CornerRadii::ZERO, 5.0);
    c.blur_backdrop(Rect::new(0.0, 0.0, 5.0, 5.0), CornerRadii::ZERO, f32::NAN);
    c.draw_layer(
        Rect::new(0.0, 0.0, 5.0, 5.0),
        Transform2D([0.0; 6]),
        1.0,
        |c| c.clear(RED),
    );
    drop(c);
    assert!(p.data.iter().all(|&b| b == 0));
}

#[test]
fn recorded_fade_keeps_only_the_pixels_around_the_tile() {
    use rusty_gui::scene::{Primitive, SceneBuilder};
    let mut scene = SceneBuilder::new();
    let mut c = Canvas::record_scaled(&mut scene, 800., 600., 2.);
    let tile = Rect::new(200., 100., 120., 80.);
    c.draw_with_opacity(tile, 0.5, |layer| layer.fill_rect(tile, RED));
    let scene = scene.finish();
    let bytes: usize = scene
        .commands
        .iter()
        .map(|cmd| match &cmd.primitive {
            Primitive::Image(image) => image.data.size_bytes(),
            _ => 0,
        })
        .sum();
    assert!(bytes <= 244 * 164 * 4, "fade retained {bytes} bytes");
    let mut replay = Pixmap::new(800, 600, 2.);
    rusty_gui::renderer::CpuRenderer::replay_to_canvas(&scene, &mut replay.canvas());
    let mut direct = Pixmap::new(800, 600, 2.);
    direct
        .canvas()
        .draw_with_opacity(tile, 0.5, |layer| layer.fill_rect(tile, RED));
    assert!(replay.data == direct.data);
}
