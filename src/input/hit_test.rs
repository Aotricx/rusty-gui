//! Window-coordinate hit testing in reverse paint order.

use super::CursorIcon;
use crate::{LayerId, Point, Rect, WidgetId};

/// How a hitbox participates in pointer routing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitBehavior {
    /// Report this hit and stop.
    Opaque,
    /// Report this hit and continue through lower layers.
    Translucent,
    /// Skip this hitbox for both hover and targeting.
    Ignore,
}

/// A composed interactive region in logical window coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hitbox {
    /// Widget receiving the event.
    pub widget: WidgetId,
    /// Interactive area before clipping.
    pub bounds: Rect,
    /// Intersection of ancestor clips, if any.
    pub clip: Option<Rect>,
    /// Paint layer, with higher layers in front.
    pub layer: LayerId,
    /// Paint order within the layer, with higher values in front.
    pub order: u32,
    /// Cursor requested by the widget.
    pub cursor: CursorIcon,
    /// Whether this region blocks hits behind it.
    pub behavior: HitBehavior,
}

impl Hitbox {
    fn contains(&self, p: Point) -> bool {
        let inside = |r: Rect| p.x >= r.x && p.x < r.right() && p.y >= r.y && p.y < r.bottom();
        self.behavior != HitBehavior::Ignore && inside(self.bounds) && self.clip.is_none_or(inside)
    }

    fn paint_order(&self) -> (LayerId, u32) {
        (self.layer, self.order)
    }
}

/// Per-frame hitboxes ordered back to front for efficient insertion in paint order.
#[derive(Debug, Default)]
pub struct HitTestIndex {
    boxes: Vec<Hitbox>,
}

impl HitTestIndex {
    /// Creates an empty index.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Discards the previous frame while retaining storage.
    pub fn clear(&mut self) {
        self.boxes.clear();
    }

    /// Registers a region. Later insertions win ties within a paint order.
    pub fn insert(&mut self, hitbox: Hitbox) {
        let key = hitbox.paint_order();
        if self
            .boxes
            .last()
            .is_none_or(|last| last.paint_order() <= key)
        {
            self.boxes.push(hitbox);
        } else {
            let index = self.boxes.partition_point(|h| h.paint_order() <= key);
            self.boxes.insert(index, hitbox);
        }
    }

    /// Lists hits front to back through the first opaque region, inclusive.
    /// Left and top edges belong to the region, right and bottom edges do not.
    #[must_use]
    pub fn hit_test(&self, p: Point) -> Vec<WidgetId> {
        let mut hits = Vec::new();
        for hit in self.boxes.iter().rev().filter(|hit| hit.contains(p)) {
            hits.push(hit.widget);
            if hit.behavior == HitBehavior::Opaque {
                break;
            }
        }
        hits
    }

    /// Returns the frontmost eligible hit without allocating a list.
    #[must_use]
    pub fn top_hit(&self, p: Point) -> Option<&Hitbox> {
        self.boxes.iter().rev().find(|hit| hit.contains(p))
    }

    /// Prefers the capture owner's frontmost eligible cursor regardless of position.
    /// Falls back to hover when the owner is absent from this frame.
    #[must_use]
    pub fn resolve_cursor(&self, p: Point, captured: Option<WidgetId>) -> CursorIcon {
        captured
            .and_then(|id| {
                self.boxes
                    .iter()
                    .rev()
                    .find(|hit| hit.widget == id && hit.behavior != HitBehavior::Ignore)
            })
            .or_else(|| self.top_hit(p))
            .map_or(CursorIcon::Default, |hit| hit.cursor)
    }
}
