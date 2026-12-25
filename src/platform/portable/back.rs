//! Going back: the gesture of a phone, from its edge or its system.
use super::PortableHost;
use crate::{
    AccessAction, AccessActionKind, BackPhase, Event, EventResponse, Key, LayoutNode, Modifiers,
    Widget, WidgetId,
};

/// What a gesture that goes back leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// A menu, dialog or sheet, which closes with Escape.
    Layer,
    /// A page over another.
    Page(WidgetId),
}

/// The innermost page that can be left. The last of several is the upper one.
fn page(node: &LayoutNode) -> Option<WidgetId> {
    let inner = node.children.iter().rev().find_map(page);
    inner.or_else(|| {
        let semantics = node.semantics.as_ref()?;
        let actions = semantics.actions.as_ref()?;
        actions.contains(&AccessActionKind::Back).then_some(node.id)
    })
}

impl<W: Widget> PortableHost<W> {
    pub(super) fn way_back(&self) -> Option<Way> {
        let layout = self.host.current_layout()?;
        if layout.has_overlay(true) {
            return Some(Way::Layer);
        }
        page(layout).map(Way::Page)
    }
    /// Whether going back leaves something in the app, and not the app itself.
    #[must_use]
    pub fn can_go_back(&self) -> bool {
        self.way_back().is_some()
    }
    /// Passes on where the gesture that goes back stands. The answer to [`BackPhase::Done`] is not
    /// `handled` when nothing in the app was left.
    pub fn go_back(&mut self, phase: BackPhase) -> EventResponse {
        let response = match self.way_back() {
            Some(Way::Page(id)) => {
                self.access_dirty = true;
                let action = AccessAction::Back(phase);
                self.host.perform_accessibility_action(id, &action)
            }
            Some(Way::Layer) if phase != BackPhase::Done => EventResponse::IGNORED,
            // What is open without a layer, such as a search, closes with Escape as well.
            _ if phase == BackPhase::Done => self.host.dispatch(&Event::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                keypad: false,
            }),
            _ => EventResponse::IGNORED,
        };
        self.dirty |= response.needs_repaint || response.request_focus || response.release_focus;
        response
    }
}
