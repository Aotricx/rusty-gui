//! Token-styled text panel shared by the debug overlay and the inspector. A panel is a real
//! [`LayoutNode`] tree (so `probe::audit_tree` and the accessibility tree can see it) that is
//! also what gets painted.

use crate::{
    AccessRole, LivePoliteness, Semantics,
    font::{self, FontWeight},
    geometry::{CornerRadii, Insets, Point, Rect},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    theme::Theme,
    widget::WidgetId,
};
use std::cell::RefCell;

/// Visual role of one panel line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Title,
    Body,
    Muted,
    Warn,
}

/// One line of panel text.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Line {
    pub text: String,
    pub tone: Tone,
}

impl Line {
    pub fn new(text: impl Into<String>, tone: Tone) -> Self {
        Self {
            text: text.into(),
            tone,
        }
    }
}

/// Which window corner a panel hugs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
}

/// Placement and semantics of a panel.
#[derive(Clone, Copy)]
pub(crate) struct Spec<'a> {
    pub corner: Corner,
    pub max_width: f32,
    pub name: &'a str,
    pub live: bool,
}

/// Stable widget ids for panel nodes (so assistive technology sees one persistent element).
#[derive(Default)]
pub(crate) struct IdPool(RefCell<Vec<WidgetId>>);

impl IdPool {
    pub fn ids(&self, count: usize) -> Vec<WidgetId> {
        let mut pool = self.0.borrow_mut();
        while pool.len() < count {
            pool.push(WidgetId::next());
        }
        pool[..count].to_vec()
    }
}

fn font_for(theme: &Theme, tone: Tone) -> (f32, FontWeight) {
    match tone {
        Tone::Title => (theme.type_scale.copy, FontWeight::SemiBold),
        _ => (theme.type_scale.label, FontWeight::Regular),
    }
}

fn color_for(theme: &Theme, tone: Tone) -> crate::color::Color {
    let p = &theme.palette;
    match tone {
        Tone::Title | Tone::Body => p.text,
        Tone::Muted => p.muted,
        Tone::Warn => p.danger,
    }
}

/// Shortens `text` with an ellipsis until it fits `width`.
fn fit(text: &str, width: f32, size: f32, weight: FontWeight) -> String {
    if font::measure_text(text, size, weight).width <= width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + "…";
        if font::measure_text(&candidate, size, weight).width <= width {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}

/// Lays out `lines` as a panel inside `area`, `margin` away from the chosen corner. Lines that
/// do not fit vertically are replaced by a closing `…` line.
pub(crate) fn layout(
    theme: &Theme,
    area: Rect,
    spec: &Spec<'_>,
    lines: &[Line],
    ids: &IdPool,
) -> LayoutNode {
    let Spec {
        corner,
        max_width,
        name,
        live,
    } = *spec;
    let s = &theme.spacing;
    let pad = s.s3;
    let width = max_width.min(area.width - 2. * s.s2).max(0.);
    let inner_width = (width - 2. * pad).max(0.);
    let x = match corner {
        Corner::TopLeft | Corner::BottomLeft => area.x + s.s2,
        Corner::TopRight => area.right() - s.s2 - width,
    };
    let room = (area.height - 2. * s.s2 - 2. * pad).max(0.);
    let mut rows: Vec<(String, Tone, f32)> = Vec::new();
    let mut used = 0.;
    for (i, line) in lines.iter().enumerate() {
        let (size, weight) = font_for(theme, line.tone);
        let height = font::measure_text("Xg", size, weight).height.ceil();
        let step = height + if rows.is_empty() { 0. } else { s.s0_5 };
        let last = i + 1 == lines.len();
        let reserve = if last {
            0.
        } else {
            font::measure_text("Xg", theme.type_scale.label, FontWeight::Regular)
                .height
                .ceil()
                + s.s0_5
        };
        if used + step + reserve > room && !rows.is_empty() {
            let (size, weight) = font_for(theme, Tone::Muted);
            let height = font::measure_text("Xg", size, weight).height.ceil();
            rows.push(("…".to_owned(), Tone::Muted, height));
            used += height + s.s0_5;
            break;
        }
        if used + step > room {
            break;
        }
        used += step;
        rows.push((
            fit(&line.text, inner_width, size, weight),
            line.tone,
            height,
        ));
    }
    let ids = ids.ids(rows.len() + 1);
    let height = used + 2. * pad;
    let top = match corner {
        Corner::BottomLeft => (area.bottom() - s.s2 - height).max(area.y),
        _ => area.y + s.s2,
    };
    let bounds = Rect::new(x, top, width, height);
    let mut y = top + pad;
    let mut children = Vec::new();
    for (i, (text, tone, height)) in rows.into_iter().enumerate() {
        let rect = Rect::new(x + pad, y, inner_width, height);
        y += height + s.s0_5;
        let fg = color_for(theme, tone);
        children.push(
            LayoutNode::new(ids[i + 1], text, WidgetRole::Text, rect).with_contrast(
                fg,
                theme.palette.surface_overlay,
                false,
            ),
        );
    }
    let summary = children
        .iter()
        .map(|c| c.label.as_str())
        .collect::<Vec<_>>()
        .join(". ");
    let role = if live {
        AccessRole::Status
    } else {
        AccessRole::Group
    };
    let mut semantics = Semantics::new(role).named(name).described(summary);
    if live {
        semantics = semantics.live(LivePoliteness::Polite);
    }
    LayoutNode::new(ids[0], name, WidgetRole::Surface, bounds)
        .with_padding(Insets::all(pad))
        .with_semantics(semantics)
        .with_children(children)
}

/// Paints a panel produced by [`layout`].
pub(crate) fn paint(c: &mut Canvas<'_>, theme: &Theme, node: &LayoutNode) {
    let r = CornerRadii::all(theme.radii.lg);
    c.draw_elevation_shadow(node.bounds, r, 2, theme.mode);
    c.fill_rounded_rect(node.bounds, r, theme.palette.surface_overlay);
    c.stroke_rounded_rect(node.bounds, r, 1., theme.palette.border_strong);
    for (i, child) in node.children.iter().enumerate() {
        let (size, weight) = if i == 0 {
            font_for(theme, Tone::Title)
        } else {
            let tone = match child.contrast {
                Some(s) if s.fg == theme.palette.muted => Tone::Muted,
                Some(s) if s.fg == theme.palette.danger => Tone::Warn,
                _ => Tone::Body,
            };
            font_for(theme, tone)
        };
        let fg = child.contrast.map_or(theme.palette.text, |s| s.fg);
        c.draw_text(
            &child.label,
            Point::new(child.bounds.x, child.bounds.y),
            size,
            weight,
            fg,
        );
    }
}
