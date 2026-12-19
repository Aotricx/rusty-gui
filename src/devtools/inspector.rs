//! Element inspector: pick an element with the pointer, walk the layout tree with the arrow
//! keys, and read its identity, accessibility semantics, geometry, reuse status and live
//! `probe::audit_tree` findings.

use super::panel::{self, Corner, IdPool, Line, Tone};
use crate::{
    AccessibilityTree,
    event::Key,
    geometry::{CornerRadii, Point, Rect},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    probe::{self, ProbeFinding},
    theme::Theme,
    tree::{Tree, reuse::SubtreeTrace},
    widget::WidgetId,
};
use std::collections::HashMap;

/// Pointer/keyboard picking state. Owned by the host; query it through
/// [`ApplicationHost::inspector`](crate::runtime::ApplicationHost::inspector).
#[derive(Default)]
pub struct Inspector {
    pub(crate) active: bool,
    pub(crate) hovered: Option<WidgetId>,
    pub(crate) selected: Option<WidgetId>,
}

impl Inspector {
    /// Whether picking is on (pointer and arrow keys are then consumed by the inspector).
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.active
    }

    /// Element under the pointer.
    #[must_use]
    pub const fn hovered(&self) -> Option<WidgetId> {
        self.hovered
    }

    /// Element chosen by click or keyboard walking.
    #[must_use]
    pub const fn selected(&self) -> Option<WidgetId> {
        self.selected
    }
}

/// Everything the inspector shows about one element.
#[derive(Debug, Clone, PartialEq)]
pub struct InspectorReport {
    /// Element identity.
    pub id: WidgetId,
    /// Layout label.
    pub label: String,
    /// Layout role.
    pub role: WidgetRole,
    /// Accessible name (explicit semantics name, else the layout label).
    pub access_name: String,
    /// Resolved accessibility role.
    pub access_role: String,
    /// Active accessibility states (`focused`, `disabled`, `checked`, ...).
    pub states: Vec<&'static str>,
    /// Border box in window coordinates.
    pub bounds: Rect,
    /// Inner content box, when distinct.
    pub content_bounds: Option<Rect>,
    /// `[left, top, right, bottom]` padding.
    pub padding: [f32; 4],
    /// Layout constraints the element was given, or the space its parent offers.
    pub constraints: String,
    /// Whether the element sits in a memoized `Lazy` subtree and what happened to it.
    pub reuse: String,
    /// `probe::audit_tree` findings for this subtree.
    pub findings: Vec<ProbeFinding>,
    /// Rectangles of the nodes the findings name, for outlining.
    pub finding_rects: Vec<Rect>,
    /// Path of ancestors from the root down to (and including) this element.
    pub path: Vec<WidgetId>,
}

pub(crate) fn path_to<'a>(
    node: &'a LayoutNode,
    id: WidgetId,
    out: &mut Vec<&'a LayoutNode>,
) -> bool {
    out.push(node);
    if node.id == id || node.children.iter().any(|c| path_to(c, id, out)) {
        return true;
    }
    out.pop();
    false
}

fn find_node(node: &LayoutNode, id: WidgetId) -> Option<&LayoutNode> {
    if node.id == id {
        return Some(node);
    }
    node.children.iter().find_map(|c| find_node(c, id))
}

/// Deepest, front-most node under `pos`.
pub(crate) fn pick(node: &LayoutNode, pos: Point) -> Option<WidgetId> {
    if !node.bounds.contains_half_open(pos) {
        return None;
    }
    node.children
        .iter()
        .rev()
        .find_map(|c| pick(c, pos))
        .or(Some(node.id))
}

/// Applies an arrow key to `current`, returning the new selection.
pub(crate) fn walk(root: &LayoutNode, current: Option<WidgetId>, key: Key) -> Option<WidgetId> {
    let Some(current) = current else {
        return Some(root.id);
    };
    let mut path = Vec::new();
    if !path_to(root, current, &mut path) {
        return Some(root.id);
    }
    let node = *path.last()?;
    let parent = path.len().checked_sub(2).and_then(|i| path.get(i)).copied();
    match key {
        Key::ArrowUp => parent.map(|p| p.id).or(Some(node.id)),
        Key::ArrowDown => node.children.first().map(|c| c.id).or(Some(node.id)),
        Key::ArrowLeft | Key::ArrowRight => {
            let siblings = parent.map(|p| p.children.as_slice())?;
            let at = siblings
                .iter()
                .position(|s| s.id == node.id && s.bounds == node.bounds)?;
            let next = if key == Key::ArrowRight {
                (at + 1).min(siblings.len() - 1)
            } else {
                at.saturating_sub(1)
            };
            siblings.get(next).map(|s| s.id)
        }
        _ => None,
    }
}

fn state_names(node: &crate::AccessibilityNode) -> Vec<&'static str> {
    let s = &node.states;
    let mut out = Vec::new();
    if node.focused {
        out.push("focused");
    }
    if s.disabled {
        out.push("disabled");
    }
    if let Some(c) = s.checked {
        out.push(match c {
            crate::Toggled::True => "checked",
            crate::Toggled::False => "unchecked",
            crate::Toggled::Mixed => "mixed",
        });
    }
    if s.selected == Some(true) {
        out.push("selected");
    }
    match s.expanded {
        Some(true) => out.push("expanded"),
        Some(false) => out.push("collapsed"),
        None => {}
    }
    if matches!(s.pressed, Some(crate::Toggled::True)) {
        out.push("pressed");
    }
    if s.read_only {
        out.push("read-only");
    }
    if s.required {
        out.push("required");
    }
    if s.invalid {
        out.push("invalid");
    }
    if s.hidden {
        out.push("hidden");
    }
    out
}

/// Everything besides the layout tree that a report reads.
pub(crate) struct Scope<'a> {
    pub viewport: Rect,
    pub compact: bool,
    pub focused: Option<WidgetId>,
    pub tree: &'a Tree,
    pub trace: &'a HashMap<WidgetId, SubtreeTrace>,
    pub reuse_enabled: bool,
}

/// Builds the report for `id`.
pub(crate) fn report(
    root: &LayoutNode,
    id: WidgetId,
    scope: &Scope<'_>,
) -> Option<InspectorReport> {
    let Scope {
        viewport,
        compact,
        focused,
        tree,
        trace,
        reuse_enabled,
    } = *scope;
    let mut path = Vec::new();
    if !path_to(root, id, &mut path) {
        return None;
    }
    let node = *path.last()?;
    let access = AccessibilityTree::from_layout(root, focused);
    let found = access.find(id);
    let (access_name, access_role, states) = match found {
        Some(a) => (
            a.label.clone(),
            format!("{:?}", a.access_role),
            state_names(a),
        ),
        None => (node.label.clone(), "Group".to_owned(), Vec::new()),
    };
    let constraints = match tree.find(id).and_then(|t| {
        t.reuse
            .borrow()
            .as_ref()
            .and_then(|slot| slot.layout.as_ref().map(|l| l.constraints))
    }) {
        Some(c) => format!(
            "min {:.0}×{:.0}  max {:.0}×{:.0}",
            c.min_width, c.min_height, c.max_width, c.max_height
        ),
        None => match path.len().checked_sub(2).and_then(|i| path.get(i)) {
            Some(parent) => {
                let space = parent.content_bounds.unwrap_or(parent.bounds);
                format!("fits parent content {:.0}×{:.0}", space.width, space.height)
            }
            None => format!("window {:.0}×{:.0}", viewport.width, viewport.height),
        },
    };
    let reuse = if !reuse_enabled {
        "frame reuse disabled".to_owned()
    } else {
        match path
            .iter()
            .rev()
            .find_map(|n| trace.get(&n.id).map(|t| (n, t)))
        {
            Some((owner, t)) => {
                let layout = match t.layout_reused {
                    Some(true) => "layout reused",
                    Some(false) => "layout computed",
                    None => "layout untouched",
                };
                let paint = match (t.paint_reused, t.moved) {
                    (Some(true), true) => "paint reused (moved)",
                    (Some(true), false) => "paint reused",
                    (Some(false), _) => "paint recorded",
                    (None, _) => "not painted",
                };
                format!("in `{}`: {layout}, {paint}", owner.label)
            }
            None => "not inside a Lazy subtree".to_owned(),
        }
    };
    let findings = probe::audit_tree(node, viewport, compact);
    let mut finding_rects = Vec::new();
    for f in &findings {
        collect_by_label(node, &f.node, &mut finding_rects);
    }
    Some(InspectorReport {
        id,
        label: node.label.clone(),
        role: node.role,
        access_name,
        access_role,
        states,
        bounds: node.bounds,
        content_bounds: node.content_bounds,
        padding: [
            node.padding.left,
            node.padding.top,
            node.padding.right,
            node.padding.bottom,
        ],
        constraints,
        reuse,
        findings,
        finding_rects,
        path: path.iter().map(|n| n.id).collect(),
    })
}

fn collect_by_label(node: &LayoutNode, label: &str, out: &mut Vec<Rect>) {
    if node.label == label {
        out.push(node.bounds);
    }
    for c in &node.children {
        collect_by_label(c, label, out);
    }
}

fn rect_text(r: Rect) -> String {
    format!("{:.0}, {:.0}  {:.0}×{:.0}", r.x, r.y, r.width, r.height)
}

fn lines(report: Option<&InspectorReport>, hint: bool) -> Vec<Line> {
    let mut out = vec![Line::new("Inspector", Tone::Title)];
    let Some(r) = report else {
        out.push(Line::new("Hover or click an element", Tone::Body));
        out.push(Line::new("Arrow keys walk the tree", Tone::Muted));
        out.push(Line::new("Esc exits the inspector", Tone::Muted));
        return out;
    };
    out.push(Line::new(r.label.clone(), Tone::Body));
    out.push(Line::new(
        format!("{:?}  ·  {:?}", r.id, r.role),
        Tone::Muted,
    ));
    out.push(Line::new(
        format!("A11y  {} “{}”", r.access_role, r.access_name),
        Tone::Body,
    ));
    if !r.states.is_empty() {
        out.push(Line::new(
            format!("States  {}", r.states.join(", ")),
            Tone::Muted,
        ));
    }
    out.push(Line::new(
        format!("Bounds  {}", rect_text(r.bounds)),
        Tone::Body,
    ));
    out.push(Line::new(
        format!(
            "Padding  L{:.0} T{:.0} R{:.0} B{:.0}",
            r.padding[0], r.padding[1], r.padding[2], r.padding[3]
        ),
        Tone::Muted,
    ));
    out.push(Line::new(format!("Layout  {}", r.constraints), Tone::Muted));
    out.push(Line::new(format!("Reuse  {}", r.reuse), Tone::Muted));
    if r.findings.is_empty() {
        out.push(Line::new("Probe  no findings", Tone::Body));
    } else {
        out.push(Line::new(
            format!("Probe  {} finding(s) outlined", r.findings.len()),
            Tone::Warn,
        ));
        for (i, f) in r.findings.iter().take(3).enumerate() {
            out.push(Line::new(
                format!("{} {:?} · {}", i + 1, f.kind, f.node),
                Tone::Warn,
            ));
        }
    }
    if hint {
        out.push(Line::new(
            "↑ parent  ↓ child  ←→ sibling  Esc exit",
            Tone::Muted,
        ));
    }
    out
}

/// Layout of the inspector panel: top-right of `area`, or top-left when it would cover the
/// selection.
pub(crate) fn layout(
    theme: &Theme,
    area: Rect,
    report: Option<&InspectorReport>,
    ids: &IdPool,
) -> LayoutNode {
    let lines = lines(report, true);
    let live = report.is_some();
    let build = |corner| {
        let spec = panel::Spec {
            corner,
            max_width: 360.,
            name: "Inspector",
            live,
        };
        panel::layout(theme, area, &spec, &lines, ids)
    };
    let right = build(Corner::TopRight);
    match report {
        Some(r) if right.bounds.intersection(&r.bounds).is_some() => build(Corner::TopLeft),
        _ => right,
    }
}

/// Paints the selection/hover/finding outlines followed by the panel.
pub(crate) fn paint(
    c: &mut Canvas<'_>,
    theme: &Theme,
    hovered: Option<(Rect, bool)>,
    report: Option<&InspectorReport>,
    panel_node: &LayoutNode,
) {
    let p = &theme.palette;
    let radii = CornerRadii::all(theme.radii.xs);
    if let Some((rect, distinct)) = hovered {
        if distinct {
            c.stroke_rounded_rect(rect, radii, 1., p.muted);
        }
    }
    if let Some(r) = report {
        c.stroke_rounded_rect(r.bounds, radii, 2., p.accent);
        for (i, rect) in r.finding_rects.iter().enumerate() {
            c.stroke_rounded_rect(*rect, radii, 2., p.danger);
            let tag = format!("{}", i + 1);
            let size = theme.type_scale.label;
            let m = crate::font::measure_text(&tag, size, crate::font::FontWeight::SemiBold);
            let tag_rect = Rect::new(
                rect.x,
                rect.y,
                m.width + 2. * theme.spacing.s1,
                m.height + theme.spacing.s0_5,
            );
            c.fill_rounded_rect(tag_rect, radii, p.surface_overlay);
            c.stroke_rounded_rect(tag_rect, radii, 1., p.danger);
            c.draw_text(
                &tag,
                Point::new(
                    tag_rect.x + theme.spacing.s1,
                    tag_rect.y + theme.spacing.s0_5 / 2.,
                ),
                size,
                crate::font::FontWeight::SemiBold,
                p.text,
            );
        }
    }
    panel::paint(c, theme, panel_node);
}

pub(crate) fn node_bounds(root: &LayoutNode, id: WidgetId) -> Option<Rect> {
    find_node(root, id).map(|n| n.bounds)
}
