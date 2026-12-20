use super::{Block, escape};
use crate::{AccessRole, AccessSort, AccessValue, AccessibilityNode, Toggled};
use std::fmt::Write;

impl Block {
    /// Publishes the resolved content and state of one accessibility subtree as
    /// read-only HTML. Only mounted rows exist in a virtualized table. Only pass
    /// nodes whose labels and values are intended for public display.
    #[must_use]
    pub fn snapshot(node: &AccessibilityNode) -> Self {
        let mut out = String::new();
        snapshot(&mut out, node);
        Self(out)
    }
}

fn table(out: &mut String, node: &AccessibilityNode) {
    let _ = write!(
        out,
        r#"<div class="table" role="region" tabindex="0" aria-label="{0}"><table><caption>{0}</caption>"#,
        escape(&node.label)
    );
    let headers = node
        .children
        .iter()
        .filter(|n| n.access_role == AccessRole::ColumnHeader && !n.states.hidden);
    if headers.clone().next().is_some() {
        out.push_str("<thead><tr>");
        for header in headers {
            let sort = match header.sort {
                Some(AccessSort::Ascending) => " aria-sort=\"ascending\"",
                Some(AccessSort::Descending) => " aria-sort=\"descending\"",
                Some(AccessSort::Other) => " aria-sort=\"other\"",
                _ => "",
            };
            let _ = write!(
                out,
                r#"<th scope="col"{sort}>{}</th>"#,
                escape(&header.label)
            );
        }
        out.push_str("</tr></thead>");
    }
    out.push_str("<tbody>");
    fn rows(out: &mut String, node: &AccessibilityNode) {
        for n in node.children.iter().filter(|n| !n.states.hidden) {
            if n.access_role == AccessRole::Row {
                out.push_str("<tr>");
                for cell in n
                    .children
                    .iter()
                    .filter(|c| c.access_role == AccessRole::Cell && !c.states.hidden)
                {
                    let _ = write!(out, "<td>{}</td>", escape(&cell.label));
                }
                out.push_str("</tr>");
            } else if n.access_role != AccessRole::Table {
                rows(out, n);
            }
        }
    }
    rows(out, node);
    out.push_str("</tbody></table></div>");
}

fn snapshot(out: &mut String, n: &AccessibilityNode) {
    use AccessRole::*;
    if n.states.hidden {
        return;
    }
    let label = escape(&n.label);
    match n.access_role {
        Heading(level) => out.push_str(&Block::heading(level, &n.label).0),
        Separator => out.push_str("<hr>"),
        Table => table(out, n),
        List | ListBox | Tree => {
            let _ = write!(out, r#"<ul aria-label="{label}">"#);
            for child in n.children.iter().filter(|c| !c.states.hidden) {
                out.push_str("<li>");
                snapshot(out, child);
                out.push_str("</li>");
            }
            out.push_str("</ul>");
        }
        Slider | ProgressBar => {
            if let Some(AccessValue::Number { now, min, max, .. }) = &n.value {
                if now.is_finite()
                    && min.is_finite()
                    && max.is_finite()
                    && min < max
                    && now >= min
                    && now <= max
                {
                    let value = n
                        .value
                        .as_ref()
                        .map(AccessValue::display)
                        .unwrap_or_default();
                    let _ = write!(
                        out,
                        r#"<label>{label} · {}<meter min="{min}" max="{max}" value="{now}"></meter></label>"#,
                        escape(&value)
                    );
                    return;
                }
            }
            let _ = write!(out, "<p>{label}</p>");
        }
        Checkbox | Radio | Switch => {
            let state = match n.states.checked {
                Some(Toggled::True) => "On",
                Some(Toggled::Mixed) => "Mixed",
                _ => "Off",
            };
            let _ = write!(out, "<p>{label} · {state}</p>");
        }
        _ => {
            if !label.is_empty() && (n.access_role != Group || n.children.is_empty()) {
                let _ = write!(out, "<p>{label}");
                if let Some(value) = &n.value {
                    let value = value.display();
                    if !value.is_empty() && value != n.label {
                        let _ = write!(out, " · {}", escape(&value));
                    }
                }
                out.push_str("</p>");
            }
            for child in &n.children {
                snapshot(out, child);
            }
        }
    }
}

// Icons are drawn by the same routine that paints the native controls. The icon
// module uses the 24-unit grid, round line caps, circles and uniform outlines.
impl Block {
    /// Decorative, scalable copy of a vector icon. Pair with a text label.
    #[must_use]
    pub fn icon(name: crate::IconName) -> Self {
        use crate::{
            Canvas, Color, Rect,
            scene::{Primitive, SceneBuilder},
        };
        let mut scene = SceneBuilder::new();
        let size = 24.;
        let mut canvas = Canvas::record(&mut scene, size, size);
        crate::widgets::draw_icon(
            &mut canvas,
            Rect::new(0., 0., size, size),
            name,
            1.75,
            Color::WHITE,
        );
        let mut svg = String::from(
            r#"<svg aria-hidden="true" focusable="false" viewBox="0 0 24 24" class="icon" stroke="currentColor" stroke-linecap="round" fill="none">"#,
        );
        for cmd in scene.finish().commands {
            match cmd.primitive {
                Primitive::Line(l) => {
                    let _ = write!(
                        svg,
                        r#"<path d="M{} {}L{} {}" stroke-width="{}"/>"#,
                        l.a.x, l.a.y, l.b.x, l.b.y, l.width
                    );
                }
                Primitive::Circle(c) => {
                    let _ = write!(
                        svg,
                        r#"<circle cx="{}" cy="{}" r="{}" fill="currentColor" stroke="none"/>"#,
                        c.center.x, c.center.y, c.radius
                    );
                }
                Primitive::Quad(q) => {
                    let r = q.bounds;
                    let w = q.border_width;
                    let d = w / 2.;
                    let fill = if q.fill.a == 0 {
                        "none"
                    } else {
                        "currentColor"
                    };
                    let _ = write!(
                        svg,
                        r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}" stroke-width="{w}" fill="{fill}"/>"#,
                        r.x + d,
                        r.y + d,
                        (r.width - w).max(0.),
                        (r.height - w).max(0.),
                        (q.radii.top_left - d).max(0.)
                    );
                }
                _ => {}
            }
        }
        svg.push_str("</svg>");
        Self(svg)
    }
}
