//! Draws a scene into a [`Frame`] in the sketchy style, and measures elements.

use super::crop::Crop;
use super::fonts::Letters;
use super::frame;
use super::rough::{Op, SetKind};
use super::scene::{Element, ElementKind, Scene};
use super::shape::{Ink, ShapeSet, freedraw_ops, shape_sets};
use crate::graphics::{
    Fill, FillRule, Frame, ImageInstance, LineCap, LineJoin, Path, PathBuilder, Polyline, Stroke,
    Transform2D,
};
use crate::scene::ImageData;
use crate::{Color, FontWeight, Point, Rect, font};
use std::collections::HashMap;
use std::rc::Rc;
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

/// Excalidraw's dark mode, applied to a color: its canvas filter is `invert(93%)` followed
/// by `hue-rotate(180deg)`, so light ink turns light-on-dark and hues are preserved.
pub fn themed(c: Color, dark: bool) -> Color {
    if !dark || c.a == 0 {
        return c;
    }
    let inv = |v: u8| {
        let v = f64::from(v) / 255.;
        v * (1. - 0.93) + (1. - v) * 0.93
    };
    let (r, g, b) = (inv(c.r), inv(c.g), inv(c.b));
    let out = |m: [f64; 3]| ((m[0] * r + m[1] * g + m[2] * b).clamp(0., 1.) * 255.).round() as u8;
    Color {
        r: out([-0.574, 1.43, 0.144]),
        g: out([0.426, 0.43, 0.144]),
        b: out([0.426, 1.43, -0.856]),
        a: c.a,
    }
}

fn tint(color: &str, opacity: f64, dark: bool) -> Color {
    let c = themed(parse_color(color), dark);
    c.with_alpha((opacity / 100.) as f32)
}

/// Lines of a text element.
pub fn text_lines(e: &Element) -> Vec<&str> {
    e.text.split('\n').collect()
}

/// Width and height of the text of `e` in scene units.
pub fn measure_text_block(e: &Element) -> (f64, f64) {
    let letters = Letters::of(e);
    let lines = text_lines(e);
    let w = lines.iter().map(|l| letters.width(l)).fold(0., f64::max);
    (w, lines.len() as f64 * e.font_size * e.line_height)
}

/// Axis-aligned box `(x0, y0, x1, y1)` of the element after rotation, including stroke.
pub fn element_bounds(e: &Element) -> (f64, f64, f64, f64) {
    let (x0, y0, x1, y1) = if e.kind.is_linear() && !e.points.is_empty() {
        let (a, b, c, d) = e.points_bounds();
        (e.x + a, e.y + b, e.x + c, e.y + d)
    } else if e.kind == ElementKind::Frame {
        let top = f64::from(frame::name_box(e).y);
        (e.x, top, e.x + e.width, e.y + e.height)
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

/// Converts operations to a vector path.
pub fn ops_to_path(ops: &[Op]) -> Path {
    let pt = |p: (f64, f64)| crate::Point::new(p.0 as f32, p.1 as f32);
    let mut b = PathBuilder::new();
    for op in ops {
        match *op {
            Op::Move(p) => {
                b.move_to(pt(p));
            }
            Op::Line(p) => {
                b.line_to(pt(p));
            }
            Op::Curve(a, c, d) => {
                b.cubic_to(pt(a), pt(c), pt(d));
            }
        }
    }
    b.build()
}

/// Most dashes one stroke is split into.
const MAX_DASHES: f32 = 20_000.;

/// Splits stroked polylines into dashes of `on`/`off` length. A pattern that is not
/// positive and finite, or that would exceed 20,000 dashes, leaves the lines solid.
pub fn dash(polylines: &[Polyline], on: f32, off: f32) -> Vec<Polyline> {
    let total: f32 = polylines
        .iter()
        .flat_map(|l| l.points.windows(2))
        .map(|w| (w[1].x - w[0].x).hypot(w[1].y - w[0].y))
        .sum();
    let usable = |v: f32| v.is_finite() && v > 0.;
    let count = total / (on + off);
    if !usable(on) || !usable(off) || count.is_nan() || count > MAX_DASHES {
        return polylines.to_vec();
    }
    let mut out = Vec::new();
    for line in polylines {
        let mut pts = line.points.clone();
        if line.closed {
            if let Some(&f) = pts.first() {
                pts.push(f);
            }
        }
        let (mut drawing, mut left) = (true, on);
        let mut cur: Vec<Point> = Vec::new();
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            if len <= 0. {
                continue;
            }
            let mut t = 0.;
            if drawing && cur.is_empty() {
                cur.push(a);
            }
            while len - t > left {
                t += left;
                let p = Point::new(a.x + (b.x - a.x) * t / len, a.y + (b.y - a.y) * t / len);
                cur.push(p);
                if drawing {
                    out.push(Polyline {
                        points: std::mem::take(&mut cur),
                        closed: false,
                    });
                }
                drawing = !drawing;
                left = if drawing { on } else { off };
            }
            left -= len - t;
            if drawing {
                cur.push(b);
            }
        }
        if cur.len() > 1 {
            out.push(Polyline {
                points: cur,
                closed: false,
            });
        }
    }
    out
}

fn stroke_path(
    frame: &mut Frame,
    path: &Path,
    color: Color,
    width: f64,
    dash_to: Option<(f64, f64)>,
) {
    if color.a == 0 {
        return;
    }
    let stroke = Stroke {
        width: width as f32,
        color,
        join: LineJoin::Round,
        cap: LineCap::Round,
    };
    match dash_to {
        None => frame.stroke(path, stroke),
        Some((on, off)) => {
            for poly in dash(&path.flatten(0.25), on as f32, off as f32) {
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

/// Paints the sets of an element's shape: hatch and outline strokes, flat fills.
fn paint_sets(frame: &mut Frame, e: &Element, shapes: &Shapes, canvas: Color, dark: bool) {
    let alpha = (e.opacity / 100.) as f32;
    let color_of = |ink: Ink| match ink {
        Ink::Stroke => themed(parse_color(&e.stroke_color), dark).with_alpha(alpha),
        Ink::Background => themed(parse_color(&e.background_color), dark).with_alpha(alpha),
        Ink::Canvas => canvas.with_alpha(alpha),
    };
    for (s, path) in shapes.sets.iter().zip(&shapes.paths) {
        let color = color_of(s.ink);
        match s.kind {
            SetKind::Path | SetKind::FillSketch => stroke_path(frame, path, color, s.width, s.dash),
            SetKind::FillPath => {
                if color.a > 0 && !s.ops.is_empty() {
                    let rule = if s.even_odd {
                        FillRule::EvenOdd
                    } else {
                        FillRule::NonZero
                    };
                    frame.fill(path, Fill { color, rule });
                }
            }
        }
    }
}

/// The generated geometry of one element, in its own space.
pub(super) struct Shapes {
    sets: Vec<ShapeSet>,
    /// The path of each set.
    paths: Vec<Path>,
    /// The freehand body of a freedraw element.
    body: Path,
}

impl Shapes {
    fn of(e: &Element) -> Self {
        let sets = shape_sets(e);
        let body = if e.kind == ElementKind::Freedraw {
            freedraw_ops(e)
        } else {
            Vec::new()
        };
        Self {
            paths: sets.iter().map(|s| ops_to_path(&s.ops)).collect(),
            body: ops_to_path(&body),
            sets,
        }
    }
}

/// Whether two elements generate the same geometry (position, angle and colors aside).
fn same_shape(a: &Element, b: &Element) -> bool {
    let clear = |e: &Element| e.background_color.is_empty() || e.background_color == "transparent";
    a.kind == b.kind
        && a.seed == b.seed
        && a.width == b.width
        && a.height == b.height
        && a.stroke_width == b.stroke_width
        && a.stroke_style == b.stroke_style
        && a.roughness == b.roughness
        && a.fill_style == b.fill_style
        && clear(a) == clear(b)
        && a.roundness == b.roundness
        && a.simulate_pressure == b.simulate_pressure
        && a.start_arrowhead == b.start_arrowhead
        && a.end_arrowhead == b.end_arrowhead
        && a.elbowed == b.elbowed
        && a.points == b.points
        && a.pressures == b.pressures
}

/// Geometry kept between redraws, by element id.
#[derive(Default)]
pub(super) struct ShapeCache {
    entries: HashMap<String, (Element, Rc<Shapes>)>,
}

impl ShapeCache {
    pub(super) fn get(&mut self, e: &Element) -> Rc<Shapes> {
        if let Some((key, shapes)) = self.entries.get(&e.id) {
            if same_shape(key, e) {
                return shapes.clone();
            }
        }
        let shapes = Rc::new(Shapes::of(e));
        self.entries
            .insert(e.id.clone(), (e.clone(), shapes.clone()));
        shapes
    }
    /// Forgets removed elements once they outnumber the live ones.
    pub(super) fn prune(&mut self, scene: &Scene) {
        if self.entries.len() > scene.elements.len() + 64 {
            let live: std::collections::HashSet<&str> =
                scene.elements.iter().map(|e| e.id.as_str()).collect();
            self.entries.retain(|id, _| live.contains(id.as_str()));
        }
    }
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Whether the element may paint inside `view` (`(x0, y0, x1, y1)` in scene units). The
/// slack covers sketch wobble, arrowheads and text wider than its stored box.
pub(super) fn in_view(e: &Element, view: (f64, f64, f64, f64)) -> bool {
    let b = element_bounds(e);
    let size = (b.2 - b.0).max(b.3 - b.1);
    let mut slack = 64. + 4. * e.stroke_width + 20. * e.roughness + 0.1 * size;
    if e.kind == ElementKind::Text {
        let longest = e.text.split('\n').map(|l| l.chars().count()).max();
        let lines = e.text.split('\n').count();
        slack += e.font_size * (longest.unwrap_or(0) as f64 + lines as f64 * e.line_height.max(1.));
    }
    b.0 - slack <= view.2 && b.2 + slack >= view.0 && b.1 - slack <= view.3 && b.3 + slack >= view.1
}

/// Draws an element whose shape is generated in its own space, at its position.
fn draw_local(frame: &mut Frame, e: &Element, shapes: &Shapes, canvas: Color, dark: bool) {
    let at = Transform2D::translate(e.x as f32, e.y as f32);
    frame.with_transform(at, |f| {
        paint_sets(f, e, shapes, canvas, dark);
        if e.kind == ElementKind::Freedraw {
            let color = tint(&e.stroke_color, e.opacity, dark);
            if color.a > 0 && e.kind == ElementKind::Freedraw {
                f.fill(&shapes.body, Fill::new(color));
            }
        }
    });
}

fn draw_text(frame: &mut Frame, e: &Element, dark: bool) {
    let letters = Letters::of(e);
    letters.font.wear(|| {
        let color = tint(&e.stroke_color, e.opacity, dark);
        let size = letters.size;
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
            let run = crate::graphics::CanvasText::new(
                *line,
                Point::new(x, y),
                size,
                FontWeight::Regular,
                color,
            );
            frame.text(run.styled());
        }
    });
}

fn draw_image(frame: &mut Frame, e: &Element, images: &ImageCache, dark: bool) {
    let rect = Rect::new(e.x as f32, e.y as f32, e.width as f32, e.height as f32);
    let found = e.file_id.as_ref().and_then(|id| images.get(id));
    let part = found.and_then(|data| Crop::of(e)?.cut(data)).map(Arc::new);
    match part.as_ref().or(found) {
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
pub fn draw_element(
    frame: &mut Frame,
    e: &Element,
    images: &ImageCache,
    dark: bool,
    canvas: Color,
) {
    draw_element_cached(frame, e, images, dark, canvas, None);
}

/// [`draw_element`], reusing the geometry in `cache`.
pub(super) fn draw_element_cached(
    frame: &mut Frame,
    e: &Element,
    images: &ImageCache,
    dark: bool,
    canvas: Color,
    cache: Option<&mut ShapeCache>,
) {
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
        ElementKind::Frame => frame::draw(f, e, dark),
        _ => {
            let shapes = match cache {
                Some(cache) => cache.get(e),
                None => Rc::new(Shapes::of(e)),
            };
            draw_local(f, e, &shapes, canvas, dark);
        }
    };
    if e.angle.abs() > 1e-9 {
        frame.with_transform(Transform2D::rotate_about(e.angle as f32, center), draw);
    } else {
        draw(frame);
    }
}

/// The room that the line of an arrow leaves for its label `e`.
pub(super) fn label_gap(scene: &Scene, e: &Element) -> Option<Rect> {
    let on = scene.element(e.container_id.as_ref()?)?;
    (on.kind.is_linear() && !e.text.trim().is_empty()).then(|| {
        Rect::new(
            e.x as f32 - 4.,
            e.y as f32,
            e.width as f32 + 8.,
            e.height as f32,
        )
    })
}
/// Covers the line of an arrow behind its label with `canvas`.
pub(super) fn draw_label_gap(frame: &mut Frame, scene: &Scene, e: &Element, canvas: Color) {
    if let Some(gap) = label_gap(scene, e) {
        frame.fill(&PathBuilder::new().rect(gap).build(), Fill::new(canvas));
    }
}

/// Draws all visible elements bottom to top over `canvas`.
pub fn draw_scene(
    frame: &mut Frame,
    scene: &Scene,
    images: &ImageCache,
    dark: bool,
    canvas: Color,
) {
    for e in scene.visible() {
        frame::within(frame, scene, e, |f| {
            draw_label_gap(f, scene, e, canvas);
            draw_element(f, e, images, dark, canvas);
        });
    }
}
