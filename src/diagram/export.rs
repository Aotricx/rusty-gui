//! PNG and SVG export of a scene.

use super::crop::Crop;
use super::fonts::DiagramFont;
use super::frame;
use super::images;
use super::render::{
    ImageCache, draw_element, draw_label_gap, element_bounds, label_gap, parse_color, text_lines,
    themed,
};
use super::rough::{Op, SetKind};
use super::scene::{Element, ElementKind, Scene};
use super::shape::{Ink, freedraw_ops, shape_sets};
use crate::graphics::{Fill, Frame, PathBuilder, Transform2D};
use crate::untrusted::is_safe_web_link;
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

impl ExportOptions {
    /// The color the picture stands on, or `None` when it is see-through.
    #[must_use]
    pub fn page(&self) -> Option<Color> {
        let color = self.background.as_ref()?;
        Some(if self.dark && color.eq_ignore_ascii_case("#ffffff") {
            Color::rgb(18, 18, 18)
        } else {
            themed(parse_color(color), self.dark)
        })
    }
}

/// Decodes the embedded images that image elements refer to. Decoded pixels are limited
/// to [`MAX_IMAGE_BYTES`](crate::image::MAX_IMAGE_BYTES) in total; images past that are
/// left out and draw as placeholders.
pub fn decode_images(scene: &Scene) -> ImageCache {
    let mut cache = ImageCache::new();
    let files = images::referenced(&scene.files, scene.elements.iter());
    images::decode_within(&files, images::IMAGE_BUDGET, |id, data| {
        cache.insert(id, data);
        true
    });
    cache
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
    let _glyphs = crate::font_fallback::wait_scope();
    let items = chosen(scene, o);
    let (x0, y0, x1, y1) = area(&items, f64::from(o.padding))?;
    let (w, h) = (x1 - x0, y1 - y0);
    let mut scale = o.scale.clamp(1., 4.);
    // Lower the scale until the bitmap fits one decodable image; below 1x the content
    // shrinks instead, since a frame cannot rasterize at less than 1x.
    let side = 32_768.;
    let fit = 0.999
        * ((crate::image::MAX_IMAGE_BYTES / 4) as f64 / (w * h))
            .sqrt()
            .min(side / w)
            .min(side / h);
    let mut shrink = 1.;
    if f64::from(scale) > fit {
        if fit >= 1. {
            scale = fit as f32;
        } else {
            (scale, shrink) = (1., fit as f32);
        }
    }
    let size = Size::new(w as f32 * shrink, h as f32 * shrink);
    let mut images = ImageCache::new();
    let files = images::referenced(&scene.files, items.iter().copied());
    images::decode_within(&files, images::IMAGE_BUDGET, |id, data| {
        images.insert(id, data);
        true
    });
    let mut frame = Frame::new(size, scale);
    let canvas = canvas_color(o);
    if let Some(c) = o.page() {
        frame.fill(
            &PathBuilder::new()
                .rect(Rect::new(0., 0., size.width, size.height))
                .build(),
            Fill::new(c),
        );
    }
    let place =
        Transform2D::translate(-(x0 as f32), -(y0 as f32)).then(Transform2D::scale(shrink, shrink));
    frame.with_transform(place, |f| {
        for e in &items {
            frame::within(f, scene, e, |f| {
                if o.background.is_some() {
                    draw_label_gap(f, scene, e, canvas);
                }
                draw_element(f, e, &images, o.dark, canvas);
            });
        }
    });
    let image = frame.into_geometry().rasterize(scale);
    let png = crate::png::encode_png_compressed(image.width(), image.height(), image.rgba());
    (image.width() > 0 && !png.is_empty()).then_some(png)
}

/// The color outlined arrowheads are filled with: the export background, or white.
fn canvas_color(o: &ExportOptions) -> Color {
    o.page().unwrap_or_else(|| themed(Color::WHITE, o.dark))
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
            Op::Line(p) => {
                let _ = write!(d, "L{} {} ", n(p.0), n(p.1));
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

/// A link that leads to a page or writes a mail, with the scheme that was left out.
pub fn outward(link: &str) -> Option<String> {
    let link = link.trim();
    if is_safe_web_link(link) && link.split_once(':').is_some_and(|(_, to)| to.len() > 2) {
        return Some(link.to_owned());
    }
    // `example.com/page`, but not `/some/file`.
    let host = link.split(['/', '?', '#']).next()?;
    let (name, port) = host.split_once(':').unwrap_or((host, ""));
    let named = name == "localhost" || name.trim_matches('.').contains('.');
    let whole = format!("https://{link}");
    (named && port.chars().all(|c| c.is_ascii_digit()) && is_safe_web_link(&whole)).then_some(whole)
}

/// Whether an SVG may carry `url`: an inline raster image. A shared scene could otherwise
/// make the exported file fetch a remote address or load another SVG document.
fn embeddable(url: &str) -> bool {
    url.split_once(";base64,").is_some_and(|(head, _)| {
        ["png", "jpeg", "gif", "webp", "bmp"]
            .iter()
            .any(|kind| head.eq_ignore_ascii_case(&format!("data:image/{kind}")))
    })
}

fn svg_element(out: &mut String, e: &Element, scene: &Scene, dark: bool, canvas: &str) {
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
                "<text font-family=\"{}\" font-size=\"{}\" fill=\"{}\" text-anchor=\"{anchor}\" xml:space=\"preserve\">",
                DiagramFont::of(e.font_family).css(),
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
                .map(|f| f.data_url.as_str())
                .filter(|u| embeddable(u));
            match url {
                Some(u) => {
                    let crop = Crop::of(e);
                    let [x, y, w, h] = crop.map_or([e.x, e.y, e.width, e.height], |c| c.whole(e));
                    if crop.is_some() {
                        // An svg in the svg shows no more than its own box.
                        let _ = write!(
                            out,
                            "<svg x=\"{0}\" y=\"{1}\" width=\"{2}\" height=\"{3}\" viewBox=\"{0} {1} {2} {3}\">",
                            n(e.x),
                            n(e.y),
                            n(e.width),
                            n(e.height)
                        );
                    }
                    let (fx, fy) = (e.scale.0 < 0., e.scale.1 < 0.);
                    let mirror = if fx || fy {
                        let side = |on: bool, at: f64, len: f64| {
                            if on { (-1, 2. * at + len) } else { (1, 0.) }
                        };
                        let ((sx, dx), (sy, dy)) = (side(fx, x, w), side(fy, y, h));
                        format!(" transform=\"matrix({sx} 0 0 {sy} {} {})\"", n(dx), n(dy))
                    } else {
                        String::new()
                    };
                    let _ = write!(
                        out,
                        "<image href=\"{}\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" preserveAspectRatio=\"none\"{mirror}/>",
                        esc(u),
                        n(x),
                        n(y),
                        n(w),
                        n(h)
                    );
                    if crop.is_some() {
                        out.push_str("</svg>");
                    }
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
        ElementKind::Frame => {
            let _ = write!(
                out,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" rx=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"2\"/>",
                n(e.x),
                n(e.y),
                n(e.width),
                n(e.height),
                n(frame::RADIUS),
                themed(frame::LINE, dark).to_hex()
            );
            let place = frame::name_box(e);
            let _ = write!(
                out,
                "<text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"{}\" fill=\"{}\">{}</text>",
                n(f64::from(place.x)),
                n(f64::from(place.y) + frame::NAME_SIZE),
                n(frame::NAME_SIZE),
                themed(frame::NAME, dark).to_hex(),
                esc(frame::name(e))
            );
        }
        _ => {
            let origin = format!("<g transform=\"translate({} {})\">", n(e.x), n(e.y));
            out.push_str(&origin);
            for s in shape_sets(e) {
                let ink = match s.ink {
                    Ink::Stroke => stroke.clone(),
                    Ink::Background => hex(&e.background_color, dark),
                    Ink::Canvas => canvas.to_owned(),
                };
                let dashes = s
                    .dash
                    .map(|(a, b)| format!(" stroke-dasharray=\"{} {}\"", n(a), n(b)))
                    .unwrap_or_default();
                match s.kind {
                    SetKind::Path => {
                        let _ = write!(
                            out,
                            "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"{}/>",
                            d_of(&s.ops),
                            ink,
                            n(s.width),
                            dashes
                        );
                    }
                    SetKind::FillSketch => {
                        let _ = write!(
                            out,
                            "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                            d_of(&s.ops),
                            ink,
                            n(s.width)
                        );
                    }
                    SetKind::FillPath => {
                        let rule = if s.even_odd {
                            " fill-rule=\"evenodd\""
                        } else {
                            ""
                        };
                        let _ = write!(
                            out,
                            "<path d=\"{}\" fill=\"{}\" stroke=\"none\"{}/>",
                            d_of(&s.ops),
                            ink,
                            rule
                        );
                    }
                }
            }
            if e.kind == ElementKind::Freedraw {
                let _ = write!(
                    out,
                    "<path d=\"{} Z\" fill=\"{}\" stroke=\"none\"/>",
                    d_of(&freedraw_ops(e)),
                    stroke
                );
            }
            out.push_str("</g>");
        }
    }
    out.push_str("</g>");
}

/// Renders the scene to a standalone SVG document. Text names Excalidraw's fonts and what comes
/// closest to them; embedded images keep their data URLs.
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
    let canvas = hex(o.background.as_deref().unwrap_or("#ffffff"), o.dark);
    for (i, e) in items.into_iter().enumerate() {
        let frame = frame::around(scene, e);
        if let Some(r) = frame {
            let _ = write!(
                out,
                "<clipPath id=\"frame-{i}\"><rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\"/></clipPath><g clip-path=\"url(#frame-{i})\">",
                n(r.x),
                n(r.y),
                n(r.width),
                n(r.height)
            );
        }
        // Only what leads out of the drawing: a link in a shared drawing is not code to run.
        let link = e.link.as_deref().and_then(outward);
        if let Some(to) = &link {
            let _ = write!(out, "<a href=\"{}\">", esc(to));
        }
        if let Some(gap) = label_gap(scene, e).filter(|_| o.background.is_some()) {
            let _ = write!(
                out,
                "<rect x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" fill=\"{canvas}\"/>",
                n(f64::from(gap.x)),
                n(f64::from(gap.y)),
                n(f64::from(gap.width)),
                n(f64::from(gap.height)),
            );
        }
        svg_element(&mut out, e, scene, o.dark, &canvas);
        if link.is_some() {
            out.push_str("</a>");
        }
        if frame.is_some() {
            out.push_str("</g>");
        }
    }
    out.push_str("</svg>");
    out
}
