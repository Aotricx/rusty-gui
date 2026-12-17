//! Semantic actions independent of keyboard bindings.

use crate::WidgetId;

/// Stable name of a widget or application command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActionId(pub &'static str);

/// Offers an action to a leaf-first chain ending at the root.
/// Stops and returns true as soon as a handler accepts it.
pub fn dispatch_action_chain(
    action: ActionId,
    chain: &[WidgetId],
    mut handler: impl FnMut(WidgetId, ActionId) -> bool,
) -> bool {
    chain.iter().any(|&id| handler(id, action))
}
