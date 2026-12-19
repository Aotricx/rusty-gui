//! PNG and SVG export of a scene.

use super::render::{
    ImageCache, dash_pattern, draw_element, element_bounds, parse_color, text_lines, themed,
};
use super::rough::{FillKind, Op, absolute_points, sketch_element};
use super::scene::{Element, ElementKind, Scene};
use crate::graphics::{Fill, Frame, PathBuilder, Transform2D};
use crate::{Color, Rect, Size};
use std::fmt::Write;

/// What to export and how.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportOptions {
    /// Margin around the content, in scene units.
    pub padding: f32,
    /// Pixels per scene unit for PNG.
    pub scale: f32,
    /// Background color; `None` leaves the image transparent.
    pub background: Option<String>,
    /// Apply the dark-mode color mapping.
    pub dark: bool,
    /// Export only these element ids (and nothing else) when set.
    pub only: Option<Vec<String>>,
}
impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            padding: 16.,
            scale: 2.,
            background: Some("#ffffff".into()),
            dark: false,
            only: None,
        }
    }
}

/// Decodes every embedded image of the scene.
pub fn decode_images(scene: &Scene) -> ImageCache {
    scene
        .files
        .iter()
        .filter_map(|f| Some((f.id.clone(), f.decode()?)))
        .collect()
}

fn chosen<'a>(scene: &'a Scene, o: &'a ExportOptions) -> Vec<&'a Element> {
    scene
        .visible()
        .filter(|e| o.only.as_ref().is_none_or(|ids| ids.contains(&e.id)))
        .collect()
}

fn area(items: &[&Element], pad: f64) -> Option<(f64, f64, f64, f64)> {
    let b = items
        .iter()
        .map(|e| element_bounds(e))
        .reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
    Some((b.0 - pad, b.1 - pad, b.2 + pad, b.3 + pad))
}

/// Renders the scene to PNG bytes, or `None` when there is nothing to draw.
pub fn export_png(scene: &Scene, o: &ExportOptions) -> Option<Vec<u8>> {
    let items = chosen(scene, o);
    let (x0, y0, x1, y1) = area(&items, f64::from(o.padding))?;
    let size = Size::new((x1 - x0) as f32, (y1 - y0) as f32);
    let scale = o.scale.clamp(1., 4.);
    let images = decode_images(scene);
    let mut frame = Frame::new(size, scale);
    if let Some(bg) = &o.background {
        let c = themed(parse_color(bg), o.dark);
        let c = if o.dark && bg.eq_ignore_ascii_case("#ffffff") {
            Color::rgb(18, 18, 18)
        } else {
            c
        };
        frame.fill(
            &PathBuilder::new()
                .rect(Rect::new(0., 0., size.width, size.height))
                .build(),
            Fill::new(c),
        );
    }
    frame.with_transform(Transform2D::translate(-(x0 as f32), -(y0 as f32)), |f| {
        for e in &items {
            draw_element(f, e, &images, o.dark);
        }
    });
    let image = frame.into_geometry().rasterize(scale);
    Some(crate::png::encode_png(
        image.width(),
        image.height(),
        image.rgba(),
    ))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn n(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}
fn d_of(ops: &[Op]) -> String {
    let mut d = String::new();
    for op in ops {
        match op {
            Op::Move(p) => {
                let _ = write!(d, "M{} {} ", n(p.0), n(p.1));
            }
            Op::Curve(a, b, c) => {
                let _ = write!(
                    d,
                    "C{} {} {} {} {} {} ",
                    n(a.0),
                    n(a.1),
                    n(b.0),
                    n(b.1),
                    n(c.0),
                    n(c.1)
                );
            }
        }
    }
    d.trim_end().to_owned()
}
fn hex(c: &str, dark: bool) -> String {
    let k = themed(parse_color(c), dark);
    if k.a == 0 { "none".into() } else { k.to_hex() }
}

fn svg_element(out: &mut String, e: &Element, scene: &Scene, dark: bool) {
    let (cx, cy) = if e.kind.is_linear() {
        let (a, b, c, d) = e.points_bounds();
        (e.x + (a + c) / 2., e.y + (b + d) / 2.)
    } else {
        e.center()
    };
    let rot = if e.angle.abs() > 1e-9 {
        format!(
            " transform=\"rotate({} {} {})\"",
            n(e.angle.to_degrees()),
            n(cx),
            n(cy)
        )
    } else {
        String::new()
    };
    let _ = write!(
        out,
        "<g id=\"{}\" opacity=\"{}\"{}>",
        esc(&e.id),
        n(e.opacity / 100.),
        rot
    );
    let stroke = hex(&e.stroke_color, dark);
    let dashes = dash_pattern(e)
        .map(|(a, b)| format!(" stroke-dasharray=\"{} {}\"", n(a.into()), n(b.into())))
        .unwrap_or_default();
    match e.kind {
        ElementKind::Text => {
            let size = e.font_size;
            let step = size * e.line_height;
            let (anchor, x) = match e.text_align.as_str() {
                "center" => ("middle", e.x + e.width / 2.),
                "right" => ("end", e.x + e.width),
                _ => ("start", e.x),
            };
            let _ = write!(
                out,
                "<text font-family=\"Excalifont, Virgil, sans-serif\" font-size=\"{}\" fill=\"{}\" text-anchor=\"{anchor}\" xml:space=\"preserve\">",
                n(size),
                stroke
            );
            for (i, line) in text_lines(e).iter().enumerate() {
                let _ = write!(
                    out,
                    "<tspan x=\"{}\" y=\"{}\">{}</tspan>",
                    n(x),
                    n(e.y + i as f64 * step + size * 0.95),
                    esc(line)
                );
            }
            out.push_str("</text>");
        }
        ElementKind::Image => {
            let url = e
                .file_id
                .as_ref()
                .and_then(|id| scene.files.iter().find(|f| &f.id == id))
                .map(|f| f.data_url.as_str());
            match url {
                Some(u) => {
                    let _ = write!(
                        out,
                        "<image href=\"{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\"/>",
                        esc(u),
                        n(e.x),
                        n(e.y),
                        n(e.width),
                        n(e.height)
                    );
                }
                None => {
                    let _ = write!(
                        out,
                        "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"none\" stroke=\"#868e96\"/>",
                        n(e.x),
                        n(e.y),
                        n(e.width),
                        n(e.height)
                    );
                }
            }
        }
        ElementKind::Freedraw => {
            let pts = absolute_points(e);
            let d: Vec<String> = pts
                .iter()
                .enumerate()
                .map(|(i, p)| format!("{}{} {}", if i == 0 { "M" } else { "L" }, n(p.0), n(p.1)))
                .collect();
            let _ = write!(
                out,
                "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                d.join(" "),
                stroke,
                n(e.stroke_width * 1.4)
            );
        }
        _ => {
            let sk = sketch_element(e);
            if let Some((kind, ops)) = &sk.fill {
                let bg = hex(&e.background_color, dark);
                if *kind == FillKind::Solid {
                    let _ = write!(
                        out,
                        "<path d=\"{}\" fill=\"{}\" stroke=\"none\"/>",
                        d_of(ops),
                        bg
                    );
                } else {
                    let _ = write!(
                        out,
                        "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>",
                        d_of(ops),
                        bg,
                        n((e.stroke_width / 2.).max(0.5))
                    );
                }
            }
            let _ = write!(
                out,
                "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}/>",
                d_of(&sk.outline),
                stroke,
                n(e.stroke_width),
                dashes
            );
            for (ops, filled) in &sk.heads {
                let fill = if *filled { stroke.as_str() } else { "none" };
                let _ = write!(
                    out,
                    "<path d=\"{}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                    d_of(ops),
                    fill,
                    stroke,
                    n(e.stroke_width)
                );
            }
        }
    }
    out.push_str("</g>");
}

/// Renders the scene to a standalone SVG document. Text uses the font stack
/// `Excalifont, Virgil, sans-serif`; embedded images keep their data URLs.
pub fn export_svg(scene: &Scene, o: &ExportOptions) -> String {
    let items = chosen(scene, o);
    let Some((x0, y0, x1, y1)) = area(&items, f64::from(o.padding)) else {
        return "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"0\" height=\"0\"/>".to_owned();
    };
    let (w, h) = (x1 - x0, y1 - y0);
    let mut out = String::new();
    let _ = write!(
        out,
        "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\">",
        n(w),
        n(h),
        n(x0),
        n(y0),
        n(w),
        n(h)
    );
    if let Some(bg) = &o.background {
        let fill = if o.dark && bg.eq_ignore_ascii_case("#ffffff") {
            "#121212".to_owned()
        } else {
            hex(bg, o.dark)
        };
        let _ = write!(
            out,
            "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{}\"/>",
            n(x0),
            n(y0),
            n(w),
            n(h),
            fill
        );
    }
    for e in items {
        svg_element(&mut out, e, scene, o.dark);
    }
    out.push_str("</svg>");
    out
}
