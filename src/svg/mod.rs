//! In-house SVG subset: tolerant XML parsing, shapes, paths and transforms rendered through the
//! vector engine in [`crate::graphics`].
//!
//! Supported: `svg` (`viewBox`, `width`, `height`, basic `preserveAspectRatio`), `g`, `path` (full
//! `d` grammar, arcs converted to cubics), `rect` (`rx`/`ry`), `circle`, `ellipse`, `line`,
//! `polyline`, `polygon`, `use` with a local `href`, `defs`/`symbol` as `use` targets, `transform`
//! (`matrix`, `translate`, `scale`, `rotate`, `skewX`, `skewY`), presentation attributes and
//! inline `style` (`fill`, `stroke`, `stroke-width`, `stroke-linecap`, `stroke-linejoin`,
//! `opacity`, `fill-opacity`, `stroke-opacity`, `fill-rule`), and `currentColor`, which is mapped to
//! a theme token at draw time.
//!
//! Unsupported features (gradients, patterns, filters, masks, clip paths, markers, text, images,
//! `<style>` sheets, dash arrays) are skipped and recorded in [`SvgDocument::warnings`]. Group
//! `opacity` is approximated by multiplying into each descendant paint.

pub mod data;
mod labels;
mod raster_layer;
pub mod xml;
pub use labels::SvgLabels;
pub use raster_layer::SvgRasterLayer;

use crate::graphics::{
    Fill, FillRule, Frame, LineCap, LineJoin, Path, PathBuilder, Stroke, Transform2D,
};
use crate::{Color, Point, Rect, Size};
use data::{PaintValue, parse_length, parse_number, parse_paint, parse_transform};
use std::collections::HashMap;
use xml::XmlNode;

pub use data::{parse_color, parse_number_list, parse_path_data};
pub use xml::parse as parse_xml;

/// Maximum nested `use`/group depth rendered; deeper (or cyclic) content is skipped.
const MAX_RENDER_DEPTH: usize = 32;
/// Maximum shapes retained from one document.
const MAX_SHAPES: usize = 20_000;
/// Elements walked for one document, counting every `use` expansion again. Long attributes that
/// are re-parsed on each visit cost one more per 256 bytes.
const MAX_VISITS: usize = 200_000;
/// Path commands retained across all shapes of one document.
const MAX_COMMANDS: usize = 1_000_000;
/// Largest natural width or height taken from a document.
const MAX_SIDE: f32 = 100_000.;
const KAPPA: f32 = 0.552_284_7;

/// How a paint resolves at draw time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SvgPaint {
    /// Nothing is painted.
    None,
    /// A literal sRGB color from the source.
    Color(Color),
    /// `currentColor`, replaced by the caller's tint token.
    Current,
}

/// One drawable shape with fully resolved style and cumulative transform.
#[derive(Debug, Clone)]
pub struct SvgShape {
    /// Geometry in the shape's local coordinates.
    pub path: Path,
    /// Local-to-viewBox transform including all ancestors.
    pub transform: Transform2D,
    /// Interior paint.
    pub fill: SvgPaint,
    /// Interior opacity including `opacity` and `fill-opacity`.
    pub fill_alpha: f32,
    /// Fill rule.
    pub fill_rule: FillRule,
    /// Outline paint.
    pub stroke: SvgPaint,
    /// Outline opacity including `opacity` and `stroke-opacity`.
    pub stroke_alpha: f32,
    /// Outline width in local units.
    pub stroke_width: f32,
    /// Outline end style.
    pub cap: LineCap,
    /// Outline corner style.
    pub join: LineJoin,
}

/// Horizontal or vertical alignment of `preserveAspectRatio`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    /// Align to the minimum edge.
    Min,
    /// Center.
    Mid,
    /// Align to the maximum edge.
    Max,
}

/// Parsed `preserveAspectRatio`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AspectRatio {
    /// Horizontal alignment; `None` stretches (`preserveAspectRatio="none"`).
    pub align: Option<(Align, Align)>,
    /// `true` for `slice` (cover), `false` for `meet` (contain).
    pub slice: bool,
}

impl Default for AspectRatio {
    fn default() -> Self {
        Self {
            align: Some((Align::Mid, Align::Mid)),
            slice: false,
        }
    }
}

impl AspectRatio {
    fn mapping(self, vb: Rect, bounds: Rect) -> Transform2D {
        let (sx, sy) = (bounds.width / vb.width, bounds.height / vb.height);
        let Some((ax, ay)) = self.align else {
            return Transform2D::translate(-vb.x, -vb.y)
                .then(Transform2D::scale(sx, sy))
                .then(Transform2D::translate(bounds.x, bounds.y));
        };
        let s = if self.slice { sx.max(sy) } else { sx.min(sy) };
        let free = |avail: f32, used: f32, a: Align| match a {
            Align::Min => 0.,
            Align::Mid => (avail - used) * 0.5,
            Align::Max => avail - used,
        };
        let dx = bounds.x + free(bounds.width, vb.width * s, ax);
        let dy = bounds.y + free(bounds.height, vb.height * s, ay);
        Transform2D::translate(-vb.x, -vb.y)
            .then(Transform2D::scale(s, s))
            .then(Transform2D::translate(dx, dy))
    }

    /// Parses `none`, or `xMinYMin` … `xMaxYMax` optionally followed by `meet` / `slice`.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut parts = text.split_whitespace().filter(|p| *p != "defer");
        let align = parts.next().unwrap_or("xMidYMid");
        let slice = parts.next() == Some("slice");
        if align == "none" {
            return Self { align: None, slice };
        }
        let pick = |s: &str| match s {
            "Min" => Some(Align::Min),
            "Mid" => Some(Align::Mid),
            "Max" => Some(Align::Max),
            _ => None,
        };
        let parsed = align
            .strip_prefix('x')
            .and_then(|r| r.split_once('Y'))
            .and_then(|(x, y)| Some((pick(x)?, pick(y)?)));
        Self {
            align: Some(parsed.unwrap_or((Align::Mid, Align::Mid))),
            slice,
        }
    }
}

/// A parsed, immutable SVG document ready to draw at any size.
#[derive(Debug, Clone)]
pub struct SvgDocument {
    view_box: Rect,
    size: Size,
    aspect: AspectRatio,
    shapes: Vec<SvgShape>,
    warnings: Vec<String>,
}

#[derive(Clone)]
struct Style {
    fill: PaintValue,
    stroke: PaintValue,
    stroke_width: f32,
    fill_rule: FillRule,
    cap: LineCap,
    join: LineJoin,
    fill_opacity: f32,
    stroke_opacity: f32,
    opacity: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            fill: PaintValue::Color(Color::BLACK),
            stroke: PaintValue::None,
            stroke_width: 1.,
            fill_rule: FillRule::NonZero,
            cap: LineCap::Butt,
            join: LineJoin::Miter,
            fill_opacity: 1.,
            stroke_opacity: 1.,
            opacity: 1.,
        }
    }
}

struct Builder<'a> {
    ids: HashMap<&'a str, &'a XmlNode>,
    shapes: Vec<SvgShape>,
    warnings: Vec<String>,
    reference: (f32, f32),
    /// Elements currently being drawn, so a `use` cannot re-enter one of them.
    ancestors: Vec<&'a XmlNode>,
    visits: usize,
    commands: usize,
    /// Geometry parsed once per element, however often `use` repeats it.
    paths: HashMap<*const XmlNode, Option<Path>>,
}

/// An attribute value cut short enough to quote in a warning.
fn quoted(value: &str) -> String {
    let cut: String = value.chars().take(64).collect();
    crate::untrusted::display_text(&cut).into_owned()
}

fn collect_ids<'a>(node: &'a XmlNode, ids: &mut HashMap<&'a str, &'a XmlNode>) {
    if let Some(id) = node.attr("id") {
        ids.entry(id).or_insert(node);
    }
    for child in &node.children {
        collect_ids(child, ids);
    }
}

fn opacity(text: &str) -> Option<f32> {
    let t = text.trim();
    let v = match t.strip_suffix('%') {
        Some(p) => parse_number(p)? / 100.,
        None => parse_number(t)?,
    };
    Some(v.clamp(0., 1.))
}

impl<'a> Builder<'a> {
    fn warn(&mut self, message: String) {
        if !self.warnings.contains(&message) && self.warnings.len() < 64 {
            self.warnings.push(message);
        }
    }

    fn apply(&mut self, style: &mut Style, name: &str, value: &str) {
        let value = value.trim();
        match name {
            "fill" | "stroke" => {
                let paint = match parse_paint(value) {
                    Some(PaintValue::Unsupported) => {
                        let value = quoted(value);
                        self.warn(format!("unsupported paint server in `{name}: {value}`"));
                        PaintValue::None
                    }
                    Some(p) => p,
                    None if value == "inherit" => return,
                    None => {
                        self.warn(format!("unparsable {name} `{}`", quoted(value)));
                        return;
                    }
                };
                if name == "fill" {
                    style.fill = paint;
                } else {
                    style.stroke = paint;
                }
            }
            "stroke-width" => {
                if let Some(v) = parse_length(value, self.reference.0).filter(|v| *v >= 0.) {
                    style.stroke_width = v;
                }
            }
            "stroke-linecap" => match value {
                "butt" => style.cap = LineCap::Butt,
                "round" => style.cap = LineCap::Round,
                "square" => style.cap = LineCap::Square,
                _ => {}
            },
            "stroke-linejoin" => match value {
                "miter" | "miter-clip" | "arcs" => style.join = LineJoin::Miter,
                "round" => style.join = LineJoin::Round,
                "bevel" => style.join = LineJoin::Bevel,
                _ => {}
            },
            "fill-rule" => match value {
                "nonzero" => style.fill_rule = FillRule::NonZero,
                "evenodd" => style.fill_rule = FillRule::EvenOdd,
                _ => {}
            },
            "opacity" => {
                if let Some(v) = opacity(value) {
                    style.opacity *= v;
                }
            }
            "fill-opacity" => {
                if let Some(v) = opacity(value) {
                    style.fill_opacity = v;
                }
            }
            "stroke-opacity" => {
                if let Some(v) = opacity(value) {
                    style.stroke_opacity = v;
                }
            }
            "stroke-dasharray" if value != "none" => {
                self.warn("stroke-dasharray is not supported".into());
            }
            "filter" | "mask" | "clip-path" | "marker-start" | "marker-mid" | "marker-end"
                if value != "none" =>
            {
                self.warn(format!("{name} is not supported"));
            }
            _ => {}
        }
    }

    fn style_for(&mut self, node: &XmlNode, parent: &Style) -> Style {
        let mut style = parent.clone();
        style.opacity = parent.opacity;
        for (name, value) in &node.attrs {
            self.apply(&mut style, name, value);
        }
        if let Some(inline) = node.attr("style") {
            for decl in inline.split(';') {
                if let Some((name, value)) = decl.split_once(':') {
                    self.apply(&mut style, name.trim(), value);
                }
            }
        }
        style
    }

    fn len(&self, node: &XmlNode, name: &str, reference: f32) -> f32 {
        node.attr(name)
            .and_then(|v| parse_length(v, reference))
            .unwrap_or(0.)
    }

    fn shape_path(&mut self, node: &XmlNode) -> Option<Path> {
        let (rw, rh) = self.reference;
        let mut b = PathBuilder::new();
        match node.name.as_str() {
            "path" => return Some(parse_path_data(node.attr("d")?)),
            "rect" => {
                let (x, y) = (self.len(node, "x", rw), self.len(node, "y", rh));
                let (w, h) = (self.len(node, "width", rw), self.len(node, "height", rh));
                if w <= 0. || h <= 0. {
                    return None;
                }
                let rx = node.attr("rx").and_then(|v| parse_length(v, rw));
                let ry = node.attr("ry").and_then(|v| parse_length(v, rh));
                let (rx, ry) = match (rx, ry) {
                    (Some(a), Some(b)) => (a, b),
                    (Some(a), None) => (a, a),
                    (None, Some(b)) => (b, b),
                    (None, None) => (0., 0.),
                };
                rounded_rect(
                    &mut b,
                    Rect::new(x, y, w, h),
                    rx.clamp(0., w / 2.),
                    ry.clamp(0., h / 2.),
                );
            }
            "circle" => {
                let r = self.len(node, "r", (rw + rh) / 2.);
                if r <= 0. {
                    return None;
                }
                ellipse(
                    &mut b,
                    self.len(node, "cx", rw),
                    self.len(node, "cy", rh),
                    r,
                    r,
                );
            }
            "ellipse" => {
                let (rx, ry) = (self.len(node, "rx", rw), self.len(node, "ry", rh));
                if rx <= 0. || ry <= 0. {
                    return None;
                }
                ellipse(
                    &mut b,
                    self.len(node, "cx", rw),
                    self.len(node, "cy", rh),
                    rx,
                    ry,
                );
            }
            "line" => {
                b.move_to(Point::new(
                    self.len(node, "x1", rw),
                    self.len(node, "y1", rh),
                ))
                .line_to(Point::new(
                    self.len(node, "x2", rw),
                    self.len(node, "y2", rh),
                ));
                return Some(b.build());
            }
            "polyline" | "polygon" => {
                let nums = parse_number_list(node.attr("points")?);
                let mut pairs = nums.chunks_exact(2);
                let first = pairs.next()?;
                b.move_to(Point::new(first[0], first[1]));
                for p in pairs {
                    b.line_to(Point::new(p[0], p[1]));
                }
                if node.name == "polygon" {
                    b.close();
                }
                return Some(b.build());
            }
            _ => return None,
        }
        Some(b.build())
    }

    fn walk(&mut self, node: &'a XmlNode, parent: &Style, transform: Transform2D, depth: usize) {
        if self.visits >= MAX_VISITS {
            self.warn("document too complex; content skipped".into());
            return;
        }
        let reparsed: usize = node
            .attrs
            .iter()
            .filter(|(k, _)| k != "d" && k != "points")
            .map(|(_, v)| v.len())
            .sum();
        self.visits += 1 + reparsed / 256;
        self.ancestors.push(node);
        self.visit(node, parent, transform, depth);
        self.ancestors.pop();
    }

    fn visit(&mut self, node: &'a XmlNode, parent: &Style, transform: Transform2D, depth: usize) {
        if depth > MAX_RENDER_DEPTH || self.shapes.len() >= MAX_SHAPES {
            if depth > MAX_RENDER_DEPTH {
                self.warn("nesting or `use` recursion too deep; content skipped".into());
            }
            return;
        }
        if node.attr("display") == Some("none") || node.attr("visibility") == Some("hidden") {
            return;
        }
        let own = match node.attr("transform") {
            Some(t) => match parse_transform(t) {
                Some(m) => m,
                None => {
                    self.warn(format!("invalid transform `{}`", quoted(t)));
                    Transform2D::IDENTITY
                }
            },
            None => Transform2D::IDENTITY,
        };
        let transform = own.then(transform);
        match node.name.as_str() {
            "svg" | "g" | "a" | "switch" => {
                let style = self.style_for(node, parent);
                for child in &node.children {
                    self.walk(child, &style, transform, depth + 1);
                }
            }
            "defs" | "symbol" | "metadata" | "desc" | "namedview" => {}
            "title" => {}
            "use" => {
                let href = node.attr("href").or_else(|| node.attr("xlink:href"));
                let Some(target) = href
                    .and_then(|h| h.strip_prefix('#'))
                    .and_then(|id| self.ids.get(id).copied())
                else {
                    self.warn("`use` without a resolvable local href skipped".into());
                    return;
                };
                if self.ancestors.iter().any(|a| std::ptr::eq(*a, target)) {
                    self.warn("recursive `use` skipped".into());
                    return;
                }
                let (rw, rh) = self.reference;
                let shift =
                    Transform2D::translate(self.len(node, "x", rw), self.len(node, "y", rh));
                let style = self.style_for(node, parent);
                // `symbol` content is drawn like a group when referenced.
                if target.name == "symbol" {
                    self.ancestors.push(target);
                    for child in &target.children {
                        self.walk(child, &style, shift.then(transform), depth + 1);
                    }
                    self.ancestors.pop();
                } else {
                    self.walk(target, &style, shift.then(transform), depth + 1);
                }
            }
            "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" => {
                let style = self.style_for(node, parent);
                let key = std::ptr::from_ref(node);
                let path = match self.paths.get(&key) {
                    Some(path) => path.clone(),
                    None => {
                        let path = self.shape_path(node);
                        self.paths.insert(key, path.clone());
                        path
                    }
                };
                let Some(path) = path else {
                    return;
                };
                let total = self.commands.saturating_add(path.commands().len());
                if total > MAX_COMMANDS {
                    self.warn("too much path data; shapes skipped".into());
                    return;
                }
                self.commands = total;
                let resolve = |p: PaintValue| match p {
                    PaintValue::Color(c) => SvgPaint::Color(c),
                    PaintValue::Current => SvgPaint::Current,
                    PaintValue::None | PaintValue::Unsupported => SvgPaint::None,
                };
                self.shapes.push(SvgShape {
                    path,
                    transform,
                    fill: resolve(style.fill),
                    fill_alpha: style.opacity * style.fill_opacity,
                    fill_rule: style.fill_rule,
                    stroke: resolve(style.stroke),
                    stroke_alpha: style.opacity * style.stroke_opacity,
                    stroke_width: style.stroke_width,
                    cap: style.cap,
                    join: style.join,
                });
            }
            other => self.warn(format!("unsupported element <{}> skipped", quoted(other))),
        }
    }
}

fn ellipse(b: &mut PathBuilder, cx: f32, cy: f32, rx: f32, ry: f32) {
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    b.move_to(Point::new(cx + rx, cy))
        .cubic_to(
            Point::new(cx + rx, cy + ky),
            Point::new(cx + kx, cy + ry),
            Point::new(cx, cy + ry),
        )
        .cubic_to(
            Point::new(cx - kx, cy + ry),
            Point::new(cx - rx, cy + ky),
            Point::new(cx - rx, cy),
        )
        .cubic_to(
            Point::new(cx - rx, cy - ky),
            Point::new(cx - kx, cy - ry),
            Point::new(cx, cy - ry),
        )
        .cubic_to(
            Point::new(cx + kx, cy - ry),
            Point::new(cx + rx, cy - ky),
            Point::new(cx + rx, cy),
        )
        .close();
}

fn rounded_rect(b: &mut PathBuilder, r: Rect, rx: f32, ry: f32) {
    if rx <= 0. || ry <= 0. {
        b.rect(r);
        return;
    }
    let (x, y, u, v) = (r.x, r.y, r.right(), r.bottom());
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    let p = Point::new;
    b.move_to(p(x + rx, y))
        .line_to(p(u - rx, y))
        .cubic_to(p(u - rx + kx, y), p(u, y + ry - ky), p(u, y + ry))
        .line_to(p(u, v - ry))
        .cubic_to(p(u, v - ry + ky), p(u - rx + kx, v), p(u - rx, v))
        .line_to(p(x + rx, v))
        .cubic_to(p(x + rx - kx, v), p(x, v - ry + ky), p(x, v - ry))
        .line_to(p(x, y + ry))
        .cubic_to(p(x, y + ry - ky), p(x + rx - kx, y), p(x + rx, y))
        .close();
}

/// Why a document could not be parsed at all.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SvgError {
    /// No element was found.
    Empty,
    /// The root element is not `<svg>`.
    NotSvg(String),
}

impl std::fmt::Display for SvgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => f.write_str("no XML element found"),
            Self::NotSvg(n) => write!(f, "root element is <{n}>, expected <svg>"),
        }
    }
}

impl std::error::Error for SvgError {}

impl SvgDocument {
    /// Parses SVG source. Malformed content is tolerated; only a missing or non-`svg` root fails.
    ///
    /// # Errors
    /// [`SvgError`] when no `<svg>` root exists.
    pub fn parse(source: &str) -> Result<Self, SvgError> {
        let root = xml::parse(source).ok_or(SvgError::Empty)?;
        if root.name != "svg" {
            return Err(SvgError::NotSvg(root.name));
        }
        let vb = root
            .attr("viewBox")
            .map(parse_number_list)
            .filter(|v| v.len() == 4 && v[2] > 0. && v[3] > 0.);
        let width = root
            .attr("width")
            .and_then(|v| parse_length(v, vb.as_ref().map_or(100., |v| v[2])));
        let height = root
            .attr("height")
            .and_then(|v| parse_length(v, vb.as_ref().map_or(100., |v| v[3])));
        let view_box = match (&vb, width, height) {
            (Some(v), _, _) => Rect::new(v[0], v[1], v[2], v[3]),
            (None, Some(w), Some(h)) if w > 0. && h > 0. => Rect::new(0., 0., w, h),
            _ => Rect::new(0., 0., 24., 24.),
        };
        let size = match (width, height) {
            (Some(w), Some(h)) if w > 0. && h > 0. => Size::new(w, h),
            (Some(w), None) if w > 0. => Size::new(w, w * view_box.height / view_box.width),
            (None, Some(h)) if h > 0. => Size::new(h * view_box.width / view_box.height, h),
            _ => Size::new(view_box.width, view_box.height),
        };
        let size = Size::new(size.width.min(MAX_SIDE), size.height.min(MAX_SIDE));
        let mut ids = HashMap::new();
        collect_ids(&root, &mut ids);
        let mut builder = Builder {
            ids,
            shapes: Vec::new(),
            warnings: Vec::new(),
            reference: (view_box.width, view_box.height),
            ancestors: Vec::new(),
            visits: 0,
            commands: 0,
            paths: HashMap::new(),
        };
        if vb.is_none() && (width.is_none() || height.is_none()) {
            builder.warn("missing viewBox and size; assuming 24x24".into());
        }
        builder.walk(&root, &Style::default(), Transform2D::IDENTITY, 0);
        Ok(Self {
            view_box,
            size,
            aspect: root
                .attr("preserveAspectRatio")
                .map(AspectRatio::parse)
                .unwrap_or_default(),
            shapes: builder.shapes,
            warnings: builder.warnings,
        })
    }

    /// The document viewBox in user units.
    #[must_use]
    pub fn view_box(&self) -> Rect {
        self.view_box
    }

    /// Natural size from `width`/`height`, falling back to the viewBox.
    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    /// Parsed `preserveAspectRatio`.
    #[must_use]
    pub fn aspect_ratio(&self) -> AspectRatio {
        self.aspect
    }

    /// Resolved shapes in paint order.
    #[must_use]
    pub fn shapes(&self) -> &[SvgShape] {
        &self.shapes
    }

    /// Notes about skipped or unsupported content, deduplicated.
    #[must_use]
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Transform mapping viewBox units into `bounds` according to `preserveAspectRatio`.
    #[must_use]
    pub fn view_transform(&self, bounds: Rect) -> Transform2D {
        self.aspect.mapping(self.view_box, bounds)
    }

    /// Records every shape into `frame`, fitted into `bounds` and clipped to it. `current`
    /// replaces `currentColor`.
    pub fn draw(&self, frame: &mut Frame, bounds: Rect, current: Color) {
        if bounds.is_empty() {
            return;
        }
        let view = self.view_transform(bounds);
        frame.with_clip(bounds, |frame| {
            for shape in &self.shapes {
                let color = |paint: SvgPaint, alpha: f32| match paint {
                    SvgPaint::None => None,
                    SvgPaint::Color(c) => Some(c.with_alpha(alpha)),
                    SvgPaint::Current => Some(current.with_alpha(alpha)),
                };
                frame.with_transform(shape.transform.then(view), |frame| {
                    if let Some(c) = color(shape.fill, shape.fill_alpha) {
                        frame.fill(
                            &shape.path,
                            Fill {
                                color: c,
                                rule: shape.fill_rule,
                            },
                        );
                    }
                    if let Some(c) = color(shape.stroke, shape.stroke_alpha) {
                        if shape.stroke_width > 0. {
                            let mut stroke = Stroke::new(shape.stroke_width, c);
                            stroke.cap = shape.cap;
                            stroke.join = shape.join;
                            frame.stroke(&shape.path, stroke);
                        }
                    }
                });
            }
        });
    }
}
