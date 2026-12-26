//! Resolved accessibility snapshots.
use super::model::{
    AccessActionKind, AccessRole, AccessSort, AccessStates, AccessValue, LivePoliteness, Semantics,
};
use crate::{LayoutNode, Rect, WidgetId};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

/// Coarse layout role retained for compatibility with layout-only consumers.
pub use crate::WidgetRole as Role;

/// A semantic element in logical window coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct AccessibilityNode {
    /// Stable element identity.
    pub id: WidgetId,
    /// Accessible name (explicit semantics name, else the layout label).
    pub label: String,
    /// Coarse layout category.
    pub role: Role,
    /// Resolved semantic role.
    pub access_role: AccessRole,
    /// Element bounds relative to the window content area.
    pub bounds: Rect,
    /// Whether the element accepts input.
    pub interactive: bool,
    /// Whether the element has keyboard focus.
    pub focused: bool,
    /// Longer description.
    pub description: Option<String>,
    /// Keyboard shortcut text.
    pub shortcut: Option<String>,
    /// Current value.
    pub value: Option<AccessValue>,
    /// Selected UTF-8 bytes of a text value, empty at the caret.
    pub text_selection: Option<std::ops::Range<usize>>,
    /// The misspelled words of a text value, those in view.
    pub misspelled: Vec<crate::spelling::Misspelling>,
    /// Element whose text names this one.
    pub labelled_by: Option<WidgetId>,
    /// States.
    pub states: AccessStates,
    /// Live-region politeness.
    pub live: LivePoliteness,
    /// Supported actions.
    pub actions: Vec<AccessActionKind>,
    /// Placeholder / format hint (not part of the name).
    pub placeholder: Option<String>,
    /// Stable automation identifier.
    pub identifier: Option<String>,
    /// Description of a custom role.
    pub role_description: Option<String>,
    /// Column sort state.
    pub sort: Option<AccessSort>,
    /// How deep an item of a tree is, 1 at the outside.
    pub level: Option<usize>,
    /// Which one of how many an item is, counted from 1.
    pub place: Option<(usize, usize)>,
    /// The scroll viewport that clips it. What lies outside of it can be scrolled to.
    pub viewport: Option<Rect>,
    /// Descendants in document order.
    pub children: Vec<Self>,
}

impl AccessibilityNode {
    /// Whether the node advertises `kind`.
    #[must_use]
    pub fn supports(&self, kind: AccessActionKind) -> bool {
        self.actions.contains(&kind)
    }

    /// Whether it can be scrolled into view, by itself or with the view around it.
    #[must_use]
    pub fn can_be_shown(&self) -> bool {
        self.viewport.is_some() || self.supports(AccessActionKind::ScrollIntoView)
    }

    /// The name to say before the value. A text that shows nothing but itself is named after its
    /// first words, and those come with the value anyway.
    #[must_use]
    pub fn spoken_name(&self) -> &str {
        match &self.value {
            Some(AccessValue::Text(text))
                if self.access_role == AccessRole::Document && {
                    let text = text.trim_start();
                    !text.is_empty() && text.starts_with(self.label.trim())
                } =>
            {
                ""
            }
            _ => &self.label,
        }
    }

    /// Whether this is text to read and mark, but not to write in.
    #[must_use]
    #[cfg_attr(not(unix), allow(dead_code))]
    pub(crate) fn is_reading_text(&self) -> bool {
        self.access_role == AccessRole::Document && matches!(self.value, Some(AccessValue::Text(_)))
    }

    /// Resolves one layout node (without children).
    fn resolve(node: &LayoutNode, focused: Option<WidgetId>) -> Self {
        let default = Semantics::default();
        let sem = node.semantics.as_ref().unwrap_or(&default);
        let access_role = sem
            .role
            .unwrap_or_else(|| AccessRole::from_widget_role(node.role));
        let mut states = sem.states;
        // A group is only a frame around its parts, which say for themselves what they take.
        let control = node.role == crate::WidgetRole::Control && access_role != AccessRole::Group;
        // A text to read takes no keys and is not dimmed for that.
        let text = access_role == AccessRole::Document && states.read_only;
        if !node.interactive && control && !text {
            states.disabled = true;
        }
        use AccessActionKind::{SetSelectedText, SetTextSelection, SetValue};
        let editable = !states.read_only && !states.disabled;
        let mut actions = sem.actions.clone().unwrap_or_else(|| {
            let mut implied = Semantics::default_actions(access_role, node.interactive);
            implied.retain(|kind| editable || !matches!(kind, SetValue | SetSelectedText));
            implied
        });
        // The caret of a terminal belongs to the program in it.
        let own = access_role != AccessRole::Terminal;
        if sem.text_selection.is_some() && !states.disabled && own {
            let kinds = [Some(SetTextSelection), editable.then_some(SetSelectedText)];
            for kind in kinds.into_iter().flatten() {
                if !actions.contains(&kind) {
                    actions.push(kind);
                }
            }
        }
        // What a scroll area is called in the layout says nothing about what scrolls in it.
        let label = if access_role == AccessRole::ScrollArea {
            ""
        } else {
            &node.label
        };
        Self {
            id: node.id,
            label: shown(
                sem.name
                    .as_deref()
                    .filter(|n| !n.trim().is_empty())
                    .unwrap_or(label),
            ),
            role: node.role,
            access_role,
            bounds: node.bounds,
            interactive: node.interactive,
            focused: Some(node.id) == focused,
            description: sem.description.as_deref().map(shown),
            shortcut: sem.shortcut.clone(),
            value: sem.value.clone(),
            text_selection: sem.text_selection.clone(),
            misspelled: sem.misspelled.clone(),
            labelled_by: sem.labelled_by,
            states,
            live: sem.live,
            actions,
            placeholder: sem.placeholder.clone(),
            identifier: sem.identifier.clone(),
            role_description: sem.role_description.clone(),
            sort: sem.sort,
            level: sem.level,
            place: sem.place,
            viewport: None,
            children: Vec::new(),
        }
    }

    /// `at`, or a point beside it that is on this node and on no control inside it.
    pub(crate) fn spot_clear_of_children(&self, at: crate::Point) -> Option<crate::Point> {
        let edge = self.bounds.width.min(16.) * 0.5;
        [at.x, self.bounds.x + edge, self.bounds.right() - edge]
            .into_iter()
            .map(|x| crate::Point::new(x, at.y))
            .find(|&p| {
                let covers = |n: &Self| n.interactive && n.bounds.contains_half_open(p);
                self.bounds.contains_half_open(p) && !self.children.iter().any(covers)
            })
    }

    /// Depth-first search for `id`.
    #[must_use]
    pub fn find(&self, id: WidgetId) -> Option<&Self> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }
}

/// Names and descriptions often carry text from outside the app, so hidden reordering and
/// control characters are spelled out.
fn shown(text: &str) -> String {
    crate::untrusted::display_text(text).into_owned()
}

/// Whether `node` is a layout-only wrapper that assistive technology never sees.
///
/// A non-interactive container, surface, or overlay that declares no [`Semantics`] only arranges
/// its children (a panel, a row, a decorative swatch), so the tree replaces it with its children
/// rather than exposing a nameless-or-type-named group. Declare semantics to opt a wrapper in.
#[must_use]
pub fn is_layout_only(node: &LayoutNode) -> bool {
    node.semantics.is_none()
        && !node.interactive
        && matches!(
            node.role,
            crate::WidgetRole::Container | crate::WidgetRole::Surface | crate::WidgetRole::Overlay
        )
}

/// The dialog on top, if one is open: the last [focus trap](crate::FocusPolicy::trap) that shows.
fn modal(node: &LayoutNode) -> Option<&LayoutNode> {
    if node.passive {
        return None;
    }
    let inner = node.children.iter().rev().find_map(modal);
    inner.or_else(|| (node.focus.trap && !node.bounds.is_empty()).then_some(node))
}

/// One node's place in the layout.
pub(super) struct Located {
    pub(super) bounds: Rect,
    /// The scroll viewports that clip it, outermost first.
    pub(super) path: Vec<Rect>,
    /// Every scroll viewport in the window.
    pub(super) viewports: Vec<Rect>,
}

/// Puts first what stands above, as eyes read: a widget lays out its parts in the order that suits
/// it, and a title came after all that is below it.
///
/// Only what is wholly above another one in the same column goes before it. Everything else stays as
/// the widget has it, so columns, rows and tiles keep their order, and a menu comes after the window.
fn in_reading_order(
    nodes: Vec<AccessibilityNode>,
    above: &HashSet<WidgetId>,
) -> Vec<AccessibilityNode> {
    // What is scrolled out stands at the edge of its view for all that is not in the same one.
    let seen = |n: &AccessibilityNode| match n.viewport {
        Some(v) => {
            let y = n.bounds.y.clamp(v.y, v.bottom().max(v.y));
            let bottom = n.bounds.bottom().clamp(y, v.bottom().max(y));
            Rect::new(n.bounds.x, y, n.bounds.width, bottom - y)
        }
        None => n.bounds,
    };
    let before = |a: &AccessibilityNode, b: &AccessibilityNode| {
        let (a, b) = match a.viewport == b.viewport {
            true => (a.bounds, b.bounds),
            false => (seen(a), seen(b)),
        };
        a.y < b.y && a.bottom() <= b.y + 1. && a.x + 1. < b.right() && b.x + 1. < a.right()
    };
    // A menu, and a button that floats over what came before it, stay where the widget has them.
    let floats = |i: usize| {
        let n = &nodes[i];
        n.bounds.is_empty()
            || above.contains(&n.id)
            || nodes[..i].iter().any(|m| {
                let both = m.bounds.intersection(&n.bounds);
                both.is_some_and(|r| r.width > 2. && r.height > 2.)
            })
    };
    // Nearly always there is nothing to do.
    let mut lowest = f32::MIN;
    let ordered = nodes.iter().enumerate().all(|(i, n)| {
        let shown = seen(n);
        let late = n.bounds.bottom().min(shown.bottom()) <= lowest + 1.
            && nodes[..i].iter().any(|m| before(n, m))
            && !floats(i);
        if !n.bounds.is_empty() {
            lowest = lowest.max(n.bounds.y).max(shown.y);
        }
        !late
    });
    if ordered {
        return nodes;
    }
    let free: Vec<bool> = (0..nodes.len()).map(floats).collect();
    let mut left: Vec<_> = nodes.into_iter().zip(free).collect();
    let mut out = Vec::with_capacity(left.len());
    while !left.is_empty() {
        let next = left
            .iter()
            .position(|(n, free)| *free || !left.iter().any(|(m, free)| !free && before(m, n)));
        out.push(left.remove(next.unwrap_or(0)).0);
    }
    out
}

/// A window's accessible content at one layout pass.
#[derive(Debug, Clone, PartialEq)]
pub struct AccessibilityTree {
    /// Root of the content subtree.
    pub root: AccessibilityNode,
}

impl AccessibilityTree {
    /// Snapshot geometry, semantic roles, and state without retaining the layout.
    #[must_use]
    ///
    /// Widgets may reuse their id for wrapper, row, or cell nodes. The interactive (else first)
    /// occurrence keeps the real id so actions reach the widget; other occurrences receive
    /// [`WidgetId::derived`] ids so every element is unique. Nodes marked hidden are replaced by
    /// their children.
    ///
    /// While a dialog with a focus trap is open, only it, the menus above it and live regions are
    /// in the tree: nothing behind it can be used.
    pub fn from_layout(root: &LayoutNode, focused: Option<WidgetId>) -> Self {
        Self::build(root, focused, None).0
    }

    /// Where the node [`Self::from_layout`] calls `target` is, and what clips it.
    pub(super) fn locate(root: &LayoutNode, target: WidgetId) -> Option<Located> {
        Self::build(root, None, Some(target)).1
    }

    fn build(
        root: &LayoutNode,
        focused: Option<WidgetId>,
        target: Option<WidgetId>,
    ) -> (Self, Option<Located>) {
        let mut owners: HashMap<WidgetId, (bool, usize)> = HashMap::new();
        fn scan(node: &LayoutNode, owners: &mut HashMap<WidgetId, (bool, usize)>) {
            let entry = owners.entry(node.id).or_insert((node.interactive, 0));
            entry.1 += 1;
            if node.interactive && !entry.0 {
                entry.0 = true;
            }
            for c in &node.children {
                scan(c, owners);
            }
        }
        scan(root, &mut owners);
        struct Walk {
            claimed: HashSet<WidgetId>,
            /// How many duplicates with the same id and content came before.
            repeats: HashMap<(WidgetId, u64), u32>,
            derived: HashSet<WidgetId>,
            target: Option<WidgetId>,
            found: Option<Located>,
            /// Scroll viewports around the current node, and all of them.
            path: Vec<Rect>,
            viewports: Vec<Rect>,
            /// The open dialog.
            modal: Option<*const LayoutNode>,
            /// Whether the walk came to it, and whether what it walks now can be used beside it.
            passed: bool,
            usable: bool,
            /// Everything that is drawn above the window.
            above: HashSet<WidgetId>,
        }
        fn visit(
            node: &LayoutNode,
            root_ptr: *const LayoutNode,
            focused: Option<WidgetId>,
            owners: &HashMap<WidgetId, (bool, usize)>,
            walk: &mut Walk,
            out: &mut Vec<AccessibilityNode>,
        ) {
            let usable = walk.usable;
            if walk.modal.is_some_and(|m| std::ptr::eq(m, node)) {
                walk.passed = true;
                walk.usable = true;
            } else if walk.passed && node.role == crate::WidgetRole::Overlay && !node.passive {
                walk.usable = true;
            }
            let mut resolved = AccessibilityNode::resolve(node, focused);
            let root = std::ptr::eq(node, root_ptr);
            let hidden = node.semantics.as_ref().is_some_and(|s| s.states.hidden)
                || (is_layout_only(node) && !root)
                || (resolved.access_role == AccessRole::ScrollArea && node.bounds.is_empty())
                || !(walk.usable || root || resolved.live != LivePoliteness::Off);
            resolved.viewport = match node.role {
                crate::WidgetRole::Overlay => None,
                _ => walk.path.last().copied(),
            };
            let duplicated = owners.get(&node.id).is_some_and(|o| o.1 > 1);
            if duplicated {
                let wants_real = owners
                    .get(&node.id)
                    .is_some_and(|o| o.0 == node.interactive)
                    && !walk.claimed.contains(&node.id);
                if wants_real {
                    walk.claimed.insert(node.id);
                } else {
                    // Named after what the element is, not where it comes, so inserting a
                    // row does not rename every row after it.
                    let mut hasher = DefaultHasher::new();
                    (&resolved.label, resolved.access_role).hash(&mut hasher);
                    let content = hasher.finish();
                    let repeat = walk.repeats.entry((node.id, content)).or_insert(0);
                    let mut index = (content as u32).wrapping_add(*repeat);
                    *repeat += 1;
                    let mut id = node.id.derived(index);
                    while owners.contains_key(&id) || !walk.derived.insert(id) {
                        index = index.wrapping_add(1);
                        id = node.id.derived(index);
                    }
                    resolved.id = id;
                    resolved.focused = focused == Some(id);
                }
            }
            // An overlay is drawn above everything, so no viewport around it clips it.
            let around =
                (node.role == crate::WidgetRole::Overlay).then(|| std::mem::take(&mut walk.path));
            if !hidden && walk.found.is_none() && walk.target == Some(resolved.id) {
                walk.found = Some(Located {
                    bounds: node.bounds,
                    path: walk.path.clone(),
                    viewports: Vec::new(),
                });
            }
            let scrolls = node.clip_policy == crate::ClipPolicy::ScrollViewport;
            if scrolls {
                walk.path.push(node.bounds);
                walk.viewports.push(node.bounds);
            }
            let mut children = Vec::new();
            for c in &node.children {
                visit(c, root_ptr, focused, owners, walk, &mut children);
            }
            if scrolls {
                walk.path.pop();
            }
            if let Some(around) = around {
                walk.path = around;
            }
            walk.usable = usable;
            let mut children = in_reading_order(children, &walk.above);
            if node.role == crate::WidgetRole::Overlay {
                walk.above.insert(resolved.id);
                walk.above.extend(children.iter().map(|c| c.id));
            }
            if hidden {
                out.append(&mut children);
            } else {
                if resolved.access_role == AccessRole::Button {
                    // Its own words say nothing new, and VoiceOver calls what has parts a group.
                    children.retain(|c| {
                        let words = c.access_role == AccessRole::StaticText;
                        !(words && c.children.is_empty() && resolved.label.contains(&c.label))
                    });
                }
                resolved.children = in_reading_order(children, &walk.above);
                out.push(resolved);
            }
        }
        let mut walk = Walk {
            claimed: HashSet::new(),
            repeats: HashMap::new(),
            derived: HashSet::new(),
            target,
            found: None,
            path: Vec::new(),
            viewports: Vec::new(),
            modal: modal(root).map(std::ptr::from_ref),
            passed: false,
            usable: modal(root).is_none(),
            above: HashSet::new(),
        };
        let mut top = Vec::new();
        visit(root, root, focused, &owners, &mut walk, &mut top);
        let root = if top.len() == 1 {
            top.remove(0)
        } else {
            let mut node = AccessibilityNode::resolve(root, focused);
            node.children = top;
            node
        };
        let found = walk.found.map(|found| Located {
            viewports: walk.viewports,
            ..found
        });
        (Self { root }, found)
    }

    /// Finds a node by identity.
    #[must_use]
    pub fn find(&self, id: WidgetId) -> Option<&AccessibilityNode> {
        self.root.find(id)
    }

    /// The control a focus ring at `ring` belongs to: the innermost of those that fill most of it,
    /// or else the smallest around it, as for one box of a code.
    pub(crate) fn ringed(&self, ring: Rect) -> Option<WidgetId> {
        let area = |r: Rect| r.width * r.height;
        let mut best = None;
        let mut around: Option<(WidgetId, f32)> = None;
        for node in self.iter() {
            if node.access_role.is_structural() && !node.interactive {
                continue;
            }
            let both = node.bounds.intersection(&ring).map_or(0., area);
            let own = area(node.bounds);
            let inside = both > 0.9 * area(ring) && !node.access_role.is_structural();
            if inside && node.interactive && around.is_none_or(|(_, least)| own <= least) {
                around = Some((node.id, own));
            }
            let share = both / (own + area(ring) - both).max(1.);
            if share > 0.5 && best.is_none_or(|(_, most)| share > most - 0.01) {
                best = Some((node.id, share));
            }
        }
        best.or(around).map(|(id, _)| id)
    }

    /// The one chosen item of the list, table or tree `id`, or else `id` itself.
    pub(crate) fn current(&self, id: WidgetId) -> WidgetId {
        use AccessRole as R;
        let Some(list) = self.find(id).filter(|n| {
            matches!(
                n.access_role,
                R::Tree | R::Table | R::ListBox | R::List | R::Menu | R::RadioGroup | R::TabList
            )
        }) else {
            return id;
        };
        fn chosen(node: &AccessibilityNode, out: &mut Vec<WidgetId>) {
            for child in &node.children {
                if child.states.selected == Some(true) {
                    out.push(child.id);
                }
                chosen(child, out);
            }
        }
        let mut found = Vec::new();
        chosen(list, &mut found);
        match found[..] {
            [one] => one,
            _ => id,
        }
    }

    /// Every node keyed by identity, for callers that look up many at once.
    pub(crate) fn by_id(&self) -> HashMap<WidgetId, &AccessibilityNode> {
        self.iter().map(|node| (node.id, node)).collect()
    }

    /// First node whose accessible name equals `name`.
    #[must_use]
    pub fn find_by_name(&self, name: &str) -> Option<&AccessibilityNode> {
        self.iter().find(|n| n.label == name)
    }

    /// The focused node, if any.
    #[must_use]
    pub fn focused(&self) -> Option<&AccessibilityNode> {
        self.iter().find(|n| n.focused)
    }

    /// Depth-first iterator over every node.
    pub fn iter(&self) -> impl Iterator<Item = &AccessibilityNode> {
        let mut stack = vec![&self.root];
        std::iter::from_fn(move || {
            let node = stack.pop()?;
            stack.extend(node.children.iter().rev());
            Some(node)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accessibility::uia::events_for;
    use crate::{Rect, WidgetRole};

    fn rows(names: impl Iterator<Item = String>) -> AccessibilityTree {
        let id = WidgetId::from_raw(7);
        let row = |name: String| LayoutNode::new(id, name, WidgetRole::Control, Rect::ZERO);
        let root = LayoutNode::new(
            WidgetId::from_raw(1),
            "list",
            WidgetRole::Control,
            Rect::ZERO,
        )
        .with_children(names.map(row).collect());
        AccessibilityTree::from_layout(&root, None)
    }

    #[test]
    fn inserting_a_row_renames_no_other_row() {
        let before = rows((0..5000).map(|i| format!("row {i}")));
        let after =
            rows(std::iter::once("new".to_owned()).chain((0..5000).map(|i| format!("row {i}"))));
        let events = events_for(&before, &after);
        assert!(events.len() < 5, "{} events", events.len());
    }

    #[test]
    fn identical_duplicates_still_get_distinct_ids() {
        let tree = rows((0..100).map(|_| "same".to_owned()));
        assert_eq!(tree.by_id().len(), 101);
    }
}
