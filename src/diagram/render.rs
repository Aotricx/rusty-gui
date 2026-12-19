//! Draws a scene into a [`Frame`] in the sketchy style, and measures elements.

use super::rough::{self, Op, P, dash, ops_to_path, sketch_element};
use super::scene::{Element, ElementKind, Scene};
use crate::graphics::{
    Fill, Frame, ImageInstance, LineCap, LineJoin, PathBuilder, Stroke, Transform2D,
};
use crate::scene::ImageData;
use crate::{Color, FontWeight, Point, Rect, font};
use std::collections::HashMap;
use std::sync::Arc;

/// Decoded bitmaps by file id.
pub type ImageCache = HashMap<String, Arc<ImageData>>;

/// Parses an Excalidraw color; unknown names are black, `transparent` has no alpha.
pub fn parse_color(s: &str) -> Color {
    if s == "transparent" || s.is_empty() {
        return Color::TRANSPARENT;
    }
    Color::from_hex(s).unwrap_or(Color::BLACK)
}

/// Excalidraw's dark mode inverts lightness and keeps hue; this does the same in OKLCH.
pub fn themed(c: Color, dark: bool) -> Color {
    if !dark || c.a == 0 {
        return c;
    }
    let mut k = c.to_oklch();
    k.l = (1. - k.l * 0.93).clamp(0.05, 0.98);
    let mut out = Color::from_oklch(k);
    out.a = c.a;
    out
}

fn tint(color: &str, opacity: f64, dark: bool) -> Color {
    let c = themed(parse_color(color), dark);
    c.with_alpha((opacity / 100.) as f32)
}

/// Lines of a text element.
pub fn text_lines(e: &Element) -> Vec<&str> {
    e.text.split('\n').collect()
}

/// Width and height of a text block in scene units, in the UI font.
pub fn measure_text_block(text: &str, font_size: f64, line_height: f64) -> (f64, f64) {
    let mut w = 0f64;
    let mut n = 0;
    for line in text.split('\n') {
        w = w.max(f64::from(
            font::measure_text(line, font_size as f32, FontWeight::Regular).width,
        ));
        n += 1;
    }
    (w, n as f64 * font_size * line_height)
}

/// Axis-aligned box `(x0, y0, x1, y1)` of the element after rotation, including stroke.
pub fn element_bounds(e: &Element) -> (f64, f64, f64, f64) {
    let (x0, y0, x1, y1) = if e.kind.is_linear() && !e.points.is_empty() {
        let (a, b, c, d) = e.points_bounds();
        (e.x + a, e.y + b, e.x + c, e.y + d)
    } else {
        (e.x, e.y, e.x + e.width, e.y + e.height)
    };
    let (cx, cy) = ((x0 + x1) / 2., (y0 + y1) / 2.);
    let (s, c) = e.angle.sin_cos();
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for (px, py) in [(x0, y0), (x1, y0), (x1, y1), (x0, y1)] {
        let (dx, dy) = (px - cx, py - cy);
        let (rx, ry) = (cx + dx * c - dy * s, cy + dx * s + dy * c);
        b = (b.0.min(rx), b.1.min(ry), b.2.max(rx), b.3.max(ry));
    }
    let m = e.stroke_width / 2. + e.roughness * 2.;
    (b.0 - m, b.1 - m, b.2 + m, b.3 + m)
}

/// Union of the bounds of all visible elements.
pub fn scene_bounds(scene: &Scene) -> Option<(f64, f64, f64, f64)> {
    scene
        .visible()
        .map(element_bounds)
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))
}

fn stroke_style(e: &Element, color: Color) -> Stroke {
    Stroke {
        width: e.stroke_width as f32,
        color,
        join: LineJoin::Round,
        cap: LineCap::Round,
    }
}

/// Dash pattern `(on, off)` for a stroke style, or `None` for solid.
pub fn dash_pattern(e: &Element) -> Option<(f32, f32)> {
    let w = e.stroke_width as f32;
    match e.stroke_style.as_str() {
        "dashed" => Some((8., 8. + w)),
        "dotted" => Some((1.5, 6. + w)),
        _ => None,
    }
}

fn stroke_ops(frame: &mut Frame, e: &Element, ops: &[Op], color: Color) {
    if color.a == 0 || ops.is_empty() {
        return;
    }
    let path = ops_to_path(ops);
    let stroke = stroke_style(e, color);
    match dash_pattern(e) {
        None => frame.stroke(&path, stroke),
        Some((on, off)) => {
            for poly in dash(&path.flatten(0.25), on, off) {
                let mut b = PathBuilder::new();
                for (i, p) in poly.points.iter().enumerate() {
                    if i == 0 {
                        b.move_to(*p);
                    } else {
                        b.line_to(*p);
                    }
                }
                frame.stroke(&b.build(), stroke);
            }
        }
    }
}

fn draw_sketch(frame: &mut Frame, e: &Element, dark: bool) {
    let sk = sketch_element(e);
    let stroke = tint(&e.stroke_color, e.opacity, dark);
    if let Some((kind, ops)) = &sk.fill {
        let bg = tint(&e.background_color, e.opacity, dark);
        let path = ops_to_path(ops);
        if *kind == rough::FillKind::Solid {
            frame.fill(&path, Fill::new(bg));
        } else if bg.a > 0 {
            let w = (e.stroke_width / 2.).max(0.5) as f32;
            frame.stroke(
                &path,
                Stroke {
                    width: w,
                    color: bg,
                    join: LineJoin::Round,
                    cap: LineCap::Round,
                },
            );
        }
    }
    stroke_ops(frame, e, &sk.outline, stroke);
    for (ops, filled) in &sk.heads {
        if *filled {
            frame.fill(&ops_to_path(ops), Fill::new(stroke));
        }
        let solid = Element {
            stroke_style: "solid".into(),
            ..e.clone()
        };
        stroke_ops(frame, &solid, ops, stroke);
    }
}

fn draw_freedraw(frame: &mut Frame, e: &Element, dark: bool) {
    let color = tint(&e.stroke_color, e.opacity, dark);
    let pts: Vec<P> = rough::absolute_points(e);
    let Some(first) = pts.first() else { return };
    let base = e.stroke_width * 0.9;
    let radius = |i: usize| {
        let p = if !e.simulate_pressure && e.pressures.len() == pts.len() {
            e.pressures[i]
        } else if i > 0 {
            let d = (pts[i].0 - pts[i - 1].0).hypot(pts[i].1 - pts[i - 1].1);
            (1.1 - d / 14.).clamp(0.45, 1.)
        } else {
            0.7
        };
        (base * (0.55 + 0.45 * p)).max(0.5)
    };
    if pts.len() == 1 {
        let path = PathBuilder::new()
            .circle(
                Point::new(first.0 as f32, first.1 as f32),
                (base * 0.8) as f32,
            )
            .build();
        frame.fill(&path, Fill::new(color));
        return;
    }
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for i in 0..pts.len() {
        let a = pts[i.saturating_sub(1)];
        let b = pts[(i + 1).min(pts.len() - 1)];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let l = dx.hypot(dy).max(1e-9);
        let (nx, ny) = (-dy / l, dx / l);
        let r = radius(i);
        left.push(Point::new(
            (pts[i].0 + nx * r) as f32,
            (pts[i].1 + ny * r) as f32,
        ));
        right.push(Point::new(
            (pts[i].0 - nx * r) as f32,
            (pts[i].1 - ny * r) as f32,
        ));
    }
    let mut b = PathBuilder::new();
    b.move_to(left[0]);
    for p in &left[1..] {
        b.line_to(*p);
    }
    for p in right.iter().rev() {
        b.line_to(*p);
    }
    b.close();
    let n = pts.len();
    b.circle(
        Point::new(pts[0].0 as f32, pts[0].1 as f32),
        radius(0) as f32,
    );
    b.circle(
        Point::new(pts[n - 1].0 as f32, pts[n - 1].1 as f32),
        radius(n - 1) as f32,
    );
    frame.fill(&b.build(), Fill::new(color));
}

fn draw_text(frame: &mut Frame, e: &Element, dark: bool) {
    let color = tint(&e.stroke_color, e.opacity, dark);
    let size = e.font_size as f32;
    let step = (e.font_size * e.line_height) as f32;
    let slot = (step - font::line_height(size)) / 2.;
    for (i, line) in text_lines(e).iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let w = font::measure_text(line, size, FontWeight::Regular).width;
        let x = match e.text_align.as_str() {
            "center" => e.x as f32 + (e.width as f32 - w) / 2.,
            "right" => e.x as f32 + e.width as f32 - w,
            _ => e.x as f32,
        };
        let y = e.y as f32 + i as f32 * step + slot;
        frame.text(crate::graphics::CanvasText::new(
            *line,
            Point::new(x, y),
            size,
            FontWeight::Regular,
            color,
        ));
    }
}

fn draw_image(frame: &mut Frame, e: &Element, images: &ImageCache, dark: bool) {
    let rect = Rect::new(e.x as f32, e.y as f32, e.width as f32, e.height as f32);
    let found = e.file_id.as_ref().and_then(|id| images.get(id));
    match found {
        Some(data) => {
            let (cx, cy) = e.center();
            let flip = Transform2D::translate(-(cx as f32), -(cy as f32))
                .then(Transform2D::scale(e.scale.0 as f32, e.scale.1 as f32))
                .then(Transform2D::translate(cx as f32, cy as f32));
            let data = if e.opacity < 100. {
                Arc::new(fade(data, e.opacity))
            } else {
                data.clone()
            };
            frame.with_transform(flip, |f| f.image(ImageInstance { bounds: rect, data }));
        }
        None => {
            let c = tint("#868e96", 100., dark);
            let path = PathBuilder::new().rect(rect).build();
            frame.fill(&path, Fill::new(c.with_alpha(0.2)));
            frame.stroke(&path, Stroke::new(1., c));
        }
    }
}

fn fade(d: &ImageData, opacity: f64) -> ImageData {
    let mut px = d.rgba().to_vec();
    for a in px.chunks_exact_mut(4) {
        a[3] = (f64::from(a[3]) * opacity / 100.) as u8;
    }
    ImageData::new(d.width(), d.height(), px).unwrap_or_else(|| d.clone())
}

/// Draws one element, rotated about the center of its box.
pub fn draw_element(frame: &mut Frame, e: &Element, images: &ImageCache, dark: bool) {
    let center = if e.kind.is_linear() {
        let (a, b, c, d) = e.points_bounds();
        Point::new((e.x + (a + c) / 2.) as f32, (e.y + (b + d) / 2.) as f32)
    } else {
        let (cx, cy) = e.center();
        Point::new(cx as f32, cy as f32)
    };
    let draw = |f: &mut Frame| match e.kind {
        ElementKind::Text => draw_text(f, e, dark),
        ElementKind::Image => draw_image(f, e, images, dark),
        ElementKind::Freedraw => draw_freedraw(f, e, dark),
        _ => draw_sketch(f, e, dark),
    };
    if e.angle.abs() > 1e-9 {
        frame.with_transform(Transform2D::rotate_about(e.angle as f32, center), draw);
    } else {
        draw(frame);
    }
}

/// Draws all visible elements bottom to top.
pub fn draw_scene(frame: &mut Frame, scene: &Scene, images: &ImageCache, dark: bool) {
    for e in scene.visible() {
        draw_element(frame, e, images, dark);
    }
}
