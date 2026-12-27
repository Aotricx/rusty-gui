//! Optional final paint layer for simple, horizontal diagram labels.
use super::{Transform2D, XmlNode, parse_length, parse_transform, xml};
use crate::{Canvas, Color, FontWeight, Point, Theme, font};

#[derive(Clone, Copy, Debug, Default)]
struct Style {
    size: Option<f32>,
    anchor: f32,
}

impl Style {
    fn inherit(mut self, n: &XmlNode) -> Option<Self> {
        if let Some(size) = n.attr("font-size") {
            self.size = Some(length(size).filter(|v| *v > 0.)?);
        }
        if let Some(anchor) = n.attr("text-anchor") {
            self.anchor = match anchor {
                "start" => 0.,
                "middle" => 0.5,
                "end" => 1.,
                _ => return None,
            };
        }
        Some(self)
    }
}
pub(super) fn length(s: &str) -> Option<f32> {
    if s.trim().ends_with('%') {
        None
    } else {
        parse_length(s, 0.)
    }
}
pub(super) fn transform(node: &XmlNode, parent: Transform2D) -> Option<Transform2D> {
    let own = match node.attr("transform") {
        None => Transform2D::IDENTITY,
        Some(s) => parse_transform(s)?,
    };
    let t = own.then(parent);
    let [a, b, c, d, _, _] = t.0;
    (t.0.iter().all(|x| x.is_finite()) && a > 0. && d > 0. && b == 0. && c == 0.).then_some(t)
}
pub(super) fn root(source: &str, bytes: usize, text: bool) -> Result<XmlNode, &'static str> {
    if source.len() > bytes {
        return Err("SVG exceeds input byte budget");
    }
    xml::read(source, text, true)
        .filter(|n| n.name == "svg")
        .ok_or("Missing SVG root or XML limits exceeded")
}

#[derive(Debug, Clone)]
struct Label {
    at: Point,
    transform: Transform2D,
    anchor: f32,
    runs: Vec<(String, Option<f32>)>,
}

/// Plain text and inline spans painted above all shapes. Uses the enclosing SVG tint.
/// Does not interpret scripts, stylesheets, links, font resources or rich markup.
#[derive(Default, Debug, Clone)]
pub struct SvgLabels {
    labels: Vec<Label>,
    max_size: Option<f32>,
    warnings: Vec<&'static str>,
}
impl SvgLabels {
    /// Reads labels from a document within the given byte budget.
    pub fn parse(source: &str, max_bytes: usize) -> Result<Self, &'static str> {
        let node = root(source, max_bytes, true)?;
        let mut this = Self::default();
        this.walk(&node, Style::default(), Transform2D::IDENTITY);
        Ok(this)
    }
    /// Limits scaled glyph sizes to protect the raster cache from extreme transforms.
    /// Defaults to 512 logical pixels. The theme label size is always the minimum.
    #[must_use]
    pub fn with_max_font_size(mut self, size: f32) -> Self {
        self.max_size = Some(size).filter(|v| v.is_finite() && *v > 0.);
        self
    }
    /// Plain runs in reading order.
    pub fn text(&self) -> impl Iterator<Item = &str> {
        self.labels
            .iter()
            .flat_map(|l| l.runs.iter().map(|r| r.0.as_str()))
    }
    /// Diagnostics for omitted labels.
    pub fn warnings(&self) -> &[&'static str] {
        &self.warnings
    }
    fn walk(&mut self, n: &XmlNode, parent: Style, matrix: Transform2D) {
        if n.attr("display") == Some("none") || n.attr("visibility") == Some("hidden") {
            return;
        }
        let Some((style, t)) = parent.inherit(n).zip(transform(n, matrix)) else {
            self.warnings.push("Unsupported label style or transform");
            return;
        };
        match n.name.as_str() {
            "svg" | "g" => {
                for child in &n.children {
                    self.walk(child, style, t);
                }
            }
            "text" => {
                let coord = |key| length(n.attr(key).unwrap_or("0"));
                let Some((x, y)) = coord("x").zip(coord("y")) else {
                    self.warnings.push("Unsupported label coordinates");
                    return;
                };
                let mut label = Label {
                    at: Point::new(x, y),
                    transform: t,
                    anchor: style.anchor,
                    runs: vec![],
                };
                if !runs(n, style, &mut label.runs) {
                    self.warnings.push("Unsupported text positioning or markup");
                } else if !label.runs.is_empty() {
                    self.labels.push(label);
                }
            }
            _ => {}
        }
    }
    /// Paint after shapes using the same view transform, inside the caller's clip.
    pub fn draw(&self, c: &mut Canvas<'_>, view: Transform2D, t: &Theme, color: Color) {
        let weight = FontWeight::Regular;
        let max_size = self.max_size.unwrap_or(512.).max(t.type_scale.label);
        for label in &self.labels {
            let matrix = label.transform.then(view);
            let at = matrix.transform_point(label.at);
            if !at.x.is_finite() || !at.y.is_finite() {
                continue;
            }
            let runs: Vec<_> = label
                .runs
                .iter()
                .map(|(text, size)| {
                    let size = (size.unwrap_or(t.type_scale.copy) * matrix.0[3])
                        .clamp(t.type_scale.label, max_size);
                    (text, size)
                })
                .collect();
            let widths: Vec<_> = runs
                .iter()
                .map(|(s, size)| font::measure_text(s, *size, weight).width)
                .collect();
            let mut x = at.x - label.anchor * widths.iter().sum::<f32>();
            for ((s, size), width) in runs.into_iter().zip(widths) {
                let m = font::metrics(size, weight);
                let baseline = (font::line_height(size) + m.ascent - m.descent) * 0.5;
                c.draw_text(s, Point::new(x, at.y - baseline), size, weight, color);
                x += width;
            }
        }
    }
}
fn runs(n: &XmlNode, style: Style, out: &mut Vec<(String, Option<f32>)>) -> bool {
    if ["dx", "dy", "rotate", "textLength"]
        .iter()
        .any(|k| n.attr(k).is_some())
    {
        return false;
    }
    for child in &n.children {
        if child.attr("display") == Some("none") || child.attr("visibility") == Some("hidden") {
            continue;
        }
        match child.name.as_str() {
            "" => {
                if let Some(text) = child.attr("text") {
                    out.push((text.to_owned(), style.size));
                }
            }
            "tspan"
                if ["x", "y", "transform"]
                    .iter()
                    .all(|k| child.attr(k).is_none()) =>
            {
                let Some(next) = style.inherit(child) else {
                    return false;
                };
                if next.anchor != style.anchor || !runs(child, next, out) {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}
