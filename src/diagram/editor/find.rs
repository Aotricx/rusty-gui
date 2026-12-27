//! Finding text in a large drawing, and links on shapes.

use super::super::export::outward;
use super::super::frame;
use super::super::geom::{raw_bounds, union_bounds};
use super::super::scene::{Element, ElementKind, Scene};
use super::{DiagramMessage, DiagramState, P};
use crate::{Point, Rect};

/// What the editor asks in its small field over the drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::diagram) enum Ask {
    /// Text of the drawing.
    Find,
    /// Where the selected shape leads.
    Link,
    /// The name of this frame.
    Name(String),
}

/// Side of the mark at a shape with a link.
const MARK: f32 = 18.;

/// Where the marks of shapes with a link stand, with where each leads. `to_screen` places a
/// point of the drawing.
pub fn link_marks(scene: &Scene, to_screen: impl Fn((f64, f64)) -> Point) -> Vec<(Rect, String)> {
    let marked = scene.visible().filter_map(|e| {
        let to = outward(e.link.as_deref()?)?;
        let b = raw_bounds(e);
        let corner = to_screen((b.2, b.1));
        // Clear of the handle at the corner.
        let place = Rect::new(corner.x + 2., corner.y - 14. - MARK, MARK, MARK);
        Some((place, to))
    });
    marked.collect()
}

fn holds(e: &Element, wanted: &str) -> bool {
    let text = match e.kind {
        ElementKind::Text => e.original_text.as_str(),
        ElementKind::Frame => frame::name(e),
        _ => return false,
    };
    // An older drawing has only the text as it was wrapped.
    let text = if text.is_empty() { &e.text } else { text };
    text.to_lowercase().contains(wanted)
}

impl DiagramState {
    /// The text and the frames with `wanted` in them, from the top of the drawing down.
    pub fn find(&self, wanted: &str) -> Vec<String> {
        let wanted = wanted.trim().to_lowercase();
        if wanted.is_empty() {
            return Vec::new();
        }
        let found = self.scene.visible().filter(|e| holds(e, &wanted));
        let mut found: Vec<&Element> = found.collect();
        found.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        found.into_iter().map(|e| e.id.clone()).collect()
    }
    /// Selects `id` and moves the drawing until it is in the middle.
    pub fn show(&mut self, id: &str) {
        let Some(e) = self.scene.element(id) else {
            return;
        };
        let around = e
            .container_id
            .as_deref()
            .and_then(|c| self.scene.element(c));
        let Some((x0, y0, x1, y1)) = union_bounds([around.unwrap_or(e)]) else {
            return;
        };
        self.set_selection(vec![id.to_owned()]);
        let (w, h) = (f64::from(self.view.width), f64::from(self.view.height));
        // From far away the text could not be read, from close up it would not fit.
        let fits = (w * 0.8 / (x1 - x0).max(1.)).min(h * 0.6 / (y1 - y0).max(1.));
        self.zoom = self.zoom.max(0.6).min(fits).clamp(0.1, 30.);
        self.scroll = (
            w / (2. * self.zoom) - (x0 + x1) / 2.,
            h / (2. * self.zoom) - (y0 + y1) / 2.,
        );
    }
    /// Where the selected shape leads.
    pub fn link(&self) -> Option<&str> {
        let e = self.scene.element(self.selection.first()?)?;
        e.link.as_deref().filter(|l| !l.is_empty())
    }
    /// Lets the selected shape lead to `to`, or nowhere when that is empty. `false` when `to`
    /// is no address of a page or of a person.
    pub fn set_link(&mut self, to: &str) -> bool {
        let to = to.trim();
        let link = if to.is_empty() { None } else { outward(to) };
        let Some(id) = self.selection.first().cloned() else {
            return false;
        };
        if !to.is_empty() && link.is_none() {
            return false;
        }
        self.edit(|s| {
            if let Some(e) = s.scene.element_mut(&id).filter(|e| e.link != link) {
                e.link = link;
                e.touch();
            }
        });
        true
    }
    /// Asks the owner of the editor to open where the selected shape leads.
    pub fn open_link(&mut self) {
        if let Some(to) = self.link().and_then(outward) {
            self.outbox.push(DiagramMessage::OpenLink(to));
        }
    }
    /// Where the marks of shapes with a link stand in the canvas.
    pub fn links(&self) -> Vec<(Rect, String)> {
        link_marks(&self.scene, |p: P| self.to_screen(p))
    }
    pub(super) fn hit_link(&self, pos: Point) -> Option<String> {
        let marks = self.links();
        let hit = marks.into_iter().rev();
        hit.into_iter()
            .find(|(r, _)| {
                r.inflate(if self.touch { 8. } else { 2. })
                    .contains_half_open(pos)
            })
            .map(|(_, to)| to)
    }
    pub(in crate::diagram) fn take_ask(&mut self) -> Option<Ask> {
        self.asks.take()
    }
}
