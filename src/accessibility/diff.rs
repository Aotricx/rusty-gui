//! Incremental change notifications between two accessibility snapshots.
use super::model::{AccessRole, LivePoliteness};
use super::shape::terminal_news;
use super::tree::{AccessibilityNode, AccessibilityTree};
use crate::WidgetId;
use std::collections::HashMap;

/// Which aspect of a node changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeChange {
    /// Semantic role changed.
    Role,
    /// Accessible name changed.
    Name,
    /// Description or shortcut changed.
    Description,
    /// Value changed.
    Value,
    /// Caret moved or selected text changed.
    TextSelection,
    /// States changed.
    States,
    /// Supported actions changed.
    Actions,
    /// Bounds moved or resized.
    Bounds,
    /// Child list (membership or order) changed.
    Children,
}

/// A notification produced by [`diff_trees`].
#[derive(Debug, Clone, PartialEq)]
pub enum AccessibilityChange {
    /// A node appeared.
    Created {
        /// New node.
        id: WidgetId,
        /// Its parent, `None` for the root.
        parent: Option<WidgetId>,
    },
    /// A node disappeared.
    Removed {
        /// Removed node.
        id: WidgetId,
    },
    /// A node's properties changed.
    Changed {
        /// Changed node.
        id: WidgetId,
        /// What changed.
        changes: Vec<NodeChange>,
    },
    /// Keyboard focus moved.
    FocusMoved {
        /// Previously focused node, if it still exists in either tree.
        from: Option<WidgetId>,
        /// Newly focused node.
        to: Option<WidgetId>,
    },
    /// Text that assistive technology should speak: of a live region, or what a program wrote in
    /// the terminal that has the keyboard.
    Announcement {
        /// The live region or terminal.
        id: WidgetId,
        /// Text to announce.
        text: String,
        /// Urgency.
        politeness: LivePoliteness,
    },
}

fn index<'a>(
    node: &'a AccessibilityNode,
    parent: Option<WidgetId>,
    out: &mut HashMap<WidgetId, (&'a AccessibilityNode, Option<WidgetId>)>,
    order: &mut Vec<WidgetId>,
) {
    out.insert(node.id, (node, parent));
    order.push(node.id);
    for child in &node.children {
        index(child, Some(node.id), out, order);
    }
}

pub(crate) fn announcement_text(node: &AccessibilityNode) -> String {
    // The text below the title of a message is news as well.
    match (&node.value, &node.description) {
        (Some(v), _) => v.display(),
        (None, Some(more)) if !more.trim().is_empty() => match node.label.trim() {
            "" => more.clone(),
            label if label.ends_with(['.', '!', '?', ':', '…']) => format!("{label} {more}"),
            label => format!("{label}. {more}"),
        },
        (None, _) => node.label.clone(),
    }
}

/// Diffs two snapshots by [`WidgetId`], in document order of `new` (removals last).
#[must_use]
pub fn diff_trees(old: &AccessibilityTree, new: &AccessibilityTree) -> Vec<AccessibilityChange> {
    let (mut a, mut b) = (HashMap::new(), HashMap::new());
    let (mut order_a, mut order_b) = (Vec::new(), Vec::new());
    index(&old.root, None, &mut a, &mut order_a);
    index(&new.root, None, &mut b, &mut order_b);
    let mut out = Vec::new();
    for id in &order_b {
        let Some((node, parent)) = b.get(id) else {
            continue;
        };
        let Some((before, _)) = a.get(id) else {
            out.push(AccessibilityChange::Created {
                id: *id,
                parent: *parent,
            });
            if node.live != LivePoliteness::Off {
                let text = announcement_text(node);
                if !text.is_empty() {
                    out.push(AccessibilityChange::Announcement {
                        id: *id,
                        text,
                        politeness: node.live,
                    });
                }
            }
            continue;
        };
        let mut changes = Vec::new();
        if before.access_role != node.access_role {
            changes.push(NodeChange::Role);
        }
        if before.label != node.label {
            changes.push(NodeChange::Name);
        }
        if before.description != node.description || before.shortcut != node.shortcut {
            changes.push(NodeChange::Description);
        }
        if before.value != node.value {
            changes.push(NodeChange::Value);
        }
        if before.text_selection != node.text_selection {
            changes.push(NodeChange::TextSelection);
        }
        let told = |n: &AccessibilityNode| (n.sort, n.level, n.place);
        if before.states != node.states || told(before) != told(node) {
            changes.push(NodeChange::States);
        }
        if before.actions != node.actions {
            changes.push(NodeChange::Actions);
        }
        if before.bounds != node.bounds {
            changes.push(NodeChange::Bounds);
        }
        let ids = |n: &AccessibilityNode| n.children.iter().map(|c| c.id).collect::<Vec<_>>();
        if ids(before) != ids(node) {
            changes.push(NodeChange::Children);
        }
        // A node that becomes a live region says itself, such as the chosen row of a list whose
        // search field keeps the keyboard.
        if node.live != LivePoliteness::Off
            && (before.live == LivePoliteness::Off
                || changes.contains(&NodeChange::Value)
                || changes.contains(&NodeChange::Name))
        {
            let text = announcement_text(node);
            if !text.is_empty() {
                out.push(AccessibilityChange::Announcement {
                    id: *id,
                    text,
                    politeness: node.live,
                });
            }
        }
        let typing = node.access_role == AccessRole::Terminal && node.focused;
        if typing && changes.contains(&NodeChange::Value) {
            if let Some(text) = terminal_news(before, node) {
                out.push(AccessibilityChange::Announcement {
                    id: *id,
                    text,
                    politeness: LivePoliteness::Polite,
                });
            }
        }
        if !changes.is_empty() {
            out.push(AccessibilityChange::Changed { id: *id, changes });
        }
    }
    let from = old.focused().map(|n| n.id);
    let to = new.focused().map(|n| n.id);
    if from != to {
        out.push(AccessibilityChange::FocusMoved { from, to });
    }
    for id in order_a {
        if !b.contains_key(&id) {
            out.push(AccessibilityChange::Removed { id });
        }
    }
    out
}
