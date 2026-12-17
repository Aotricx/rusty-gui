//! Persistent window overlays and dismissal routing.

use super::{PlacementRequest, PlacementResult, compute_placement};
use crate::input::FocusManager;
use crate::{LayerEntry, LayerKind, LayerStack, Point, WidgetId};

/// Owned description of overlay content rendered outside its parent's clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlayPortal {
    /// Overlay widget identity, also the focus scope for a modal.
    pub id: WidgetId,
    /// Layer interaction policy.
    pub kind: LayerKind,
    /// Current window geometry and desired alignment.
    pub placement: PlacementRequest,
    /// Whether Escape closes this overlay when it is the top interactive layer.
    pub dismiss_on_escape: bool,
    /// Whether a pointer press outside this overlay closes it.
    pub dismiss_on_outside: bool,
}

impl OverlayPortal {
    /// Creates a dismissible interactive layer or a passive tooltip.
    #[must_use]
    pub fn new(id: WidgetId, kind: LayerKind, placement: PlacementRequest) -> Self {
        Self {
            id,
            kind,
            placement,
            dismiss_on_escape: kind != LayerKind::Passive,
            dismiss_on_outside: kind != LayerKind::Passive,
        }
    }

    fn inside_rects(&self) -> impl Iterator<Item = crate::Rect> {
        let trigger = (self.kind == LayerKind::Popover && !self.placement.anchor.is_empty())
            .then_some(self.placement.anchor);
        std::iter::once(compute_placement(self.placement).bounds).chain(trigger)
    }

    fn layer(&self) -> LayerEntry {
        LayerEntry {
            id: self.id,
            kind: self.kind,
            inside_rects: self.inside_rects().collect(),
            dismiss_on_escape: self.dismiss_on_escape,
            dismiss_on_outside: self.dismiss_on_outside,
        }
    }
}

/// Window-level portal stack and its keyboard focus registry.
/// Dismissal immediately removes the layer and releases any modal focus trap.
#[derive(Debug, Default)]
pub struct OverlayManager {
    portals: Vec<OverlayPortal>,
    layers: LayerStack,
    focus: FocusManager,
}

impl OverlayManager {
    /// Creates an empty overlay stack and focus registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the window's keyboard focus state.
    #[must_use]
    pub fn focus(&self) -> &FocusManager {
        &self.focus
    }

    /// Accesses the window registry for registration, focus requests and traversal.
    pub fn focus_mut(&mut self) -> &mut FocusManager {
        &mut self.focus
    }

    /// Returns active descriptions in back-to-front paint order.
    #[must_use]
    pub fn portals(&self) -> &[OverlayPortal] {
        &self.portals
    }

    /// Returns the top interactive layer, including a nondismissible modal.
    #[must_use]
    pub fn top_interactive(&self) -> Option<WidgetId> {
        self.layers.top_interactive()
    }

    /// Opens a popover whose trigger also counts as inside for dismissal.
    pub fn open_popover(&mut self, id: WidgetId, req: PlacementRequest) -> PlacementResult {
        self.open(OverlayPortal::new(id, LayerKind::Popover, req))
    }

    /// Opens a modal, trapping focus until it closes.
    pub fn open_modal(&mut self, id: WidgetId, req: PlacementRequest) -> PlacementResult {
        self.open(OverlayPortal::new(id, LayerKind::Modal, req))
    }

    /// Opens a tooltip without intercepting Escape or pointer presses.
    pub fn open_tooltip(&mut self, id: WidgetId, req: PlacementRequest) -> PlacementResult {
        self.open(OverlayPortal::new(id, LayerKind::Passive, req))
    }

    /// Opens a portal with explicit dismissal policy. Updating an existing portal
    /// of the same kind preserves its depth and any active focus inside it.
    pub fn open(&mut self, portal: OverlayPortal) -> PlacementResult {
        if let Some(index) = self.portals.iter().position(|p| p.id == portal.id) {
            if self.portals[index].kind == portal.kind {
                if self.portals[index] != portal {
                    self.portals[index] = portal;
                    // LayerStack::push promotes an entry. Replay the layers above
                    // the changed one to preserve their relative dismissal order.
                    for p in &self.portals[index..] {
                        self.layers.push(p.layer());
                    }
                }
                return compute_placement(portal.placement);
            }
            self.close(portal.id);
        }
        if portal.kind == LayerKind::Modal {
            self.focus.push_scope(portal.id, None);
        }
        self.layers.push(portal.layer());
        self.portals.push(portal);
        compute_placement(portal.placement)
    }

    /// Updates placement and dismissal rectangles after scrolling, resizing or
    /// remeasurement. Returns `None` if the portal is no longer open.
    pub fn reposition(&mut self, id: WidgetId, req: PlacementRequest) -> Option<PlacementResult> {
        let mut portal = *self.portals.iter().find(|p| p.id == id)?;
        portal.placement = req;
        Some(self.open(portal))
    }

    /// Closes one overlay by identity. Returns whether the overlay existed.
    pub fn close(&mut self, id: WidgetId) -> bool {
        let Some(index) = self.portals.iter().position(|p| p.id == id) else {
            return false;
        };
        let portal = self.portals.remove(index);
        self.layers.remove(id);
        if portal.kind == LayerKind::Modal {
            self.focus.remove_scope(id);
        }
        true
    }

    /// Forgets removed controls and overlays, including saved focus targets.
    pub fn on_widgets_removed(&mut self, removed: &[WidgetId]) {
        self.focus.on_widgets_removed(removed);
        for &id in removed {
            self.close(id);
        }
    }

    /// Dismisses only the top interactive layer if its Escape policy allows it.
    pub fn handle_escape(&mut self) -> Option<WidgetId> {
        let id = self.layers.handle_escape()?;
        self.close(id);
        Some(id)
    }

    /// Returns the dismissed ID and whether to suppress further pointer routing.
    /// Outside presses on modals and nested popovers are consumed.
    #[must_use]
    pub fn handle_pointer_down(&mut self, pos: Point) -> (Option<WidgetId>, bool) {
        let (dismissed, consume) = self.layers.handle_pointer_down(pos);
        if let Some(id) = dismissed {
            self.close(id);
        } else if !consume {
            // A nondismissible popover may pass a press through. Limit that
            // pass-through to the innermost modal and its interactive children.
            if let Some(start) = self
                .portals
                .iter()
                .rposition(|p| p.kind == LayerKind::Modal)
            {
                let inside = self.portals[start..]
                    .iter()
                    .rev()
                    .filter(|p| p.kind != LayerKind::Passive)
                    .any(|p| p.inside_rects().any(|rect| rect.contains_half_open(pos)));
                return (None, !inside);
            }
        }
        (dismissed, consume)
    }
}
