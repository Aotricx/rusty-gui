//! NSAccessibility adapter for the platform-neutral [`crate::accessibility`] model.
//!
//! Every [`AccessibilityNode`] is exposed to VoiceOver and other clients as its own
//! `NSAccessibilityElement` subclass instance carrying role, subrole, label, value, enabled,
//! focused, selected, expanded, screen frame, parent and children. Accessibility actions
//! (press, increment, decrement, set value, show menu, focus) are routed back into the widget as
//! [`AccessAction`]s, and tree diffs are posted as `NSAccessibilityPostNotification` events
//! (focus changed, value changed, layout changed, announcement).
//!
//! The pure parts — role/subrole string mapping and the [`ElementRegistry`] that maps native
//! element slots to [`WidgetId`]s — carry no AppKit dependency and are unit-tested without a GUI
//! session.

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call. All of it runs on the main thread.

use super::{
    macos::*,
    macos_input::{NativeRange, screen_rect, string},
};
use crate::accessibility::{
    AccessAction, AccessActionKind, AccessRole, AccessSort, AccessValue, AccessibilityChange,
    AccessibilityNode, AccessibilityTree, LivePoliteness, NodeChange, Toggled, diff_trees,
    shape::{self, TableShape},
};
use crate::input::{utf8_to_utf16, utf16_to_utf8};
use crate::{LayoutNode, Rect, WidgetId};
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::sync::Once;

/// `AXRole` string for `role`.
#[must_use]
pub fn native_role(role: AccessRole) -> &'static str {
    match role {
        AccessRole::Group
        | AccessRole::TabPanel
        | AccessRole::Dialog
        | AccessRole::AlertDialog
        | AccessRole::Status
        | AccessRole::Alert
        | AccessRole::Document => "AXGroup",
        AccessRole::StaticText => "AXStaticText",
        AccessRole::Heading(_) => "AXHeading",
        AccessRole::Button => "AXButton",
        AccessRole::Checkbox | AccessRole::Switch => "AXCheckBox",
        AccessRole::Radio | AccessRole::Tab => "AXRadioButton",
        AccessRole::RadioGroup => "AXRadioGroup",
        AccessRole::Slider => "AXSlider",
        AccessRole::TextBox | AccessRole::SearchBox => "AXTextField",
        AccessRole::MultilineTextBox | AccessRole::Terminal => "AXTextArea",
        AccessRole::ComboBox => "AXComboBox",
        AccessRole::ListBox | AccessRole::List => "AXList",
        AccessRole::ListBoxOption
        | AccessRole::ListItem
        | AccessRole::Row
        | AccessRole::TreeItem => "AXRow",
        AccessRole::Menu => "AXMenu",
        AccessRole::MenuBar => "AXMenuBar",
        AccessRole::MenuItem => "AXMenuItem",
        AccessRole::TabList => "AXTabGroup",
        AccessRole::Tooltip => "AXHelpTag",
        AccessRole::Table => "AXTable",
        AccessRole::Cell | AccessRole::ColumnHeader => "AXCell",
        AccessRole::Tree => "AXOutline",
        AccessRole::ProgressBar => "AXProgressIndicator",
        AccessRole::Link => "AXLink",
        AccessRole::Image => "AXImage",
        AccessRole::ScrollArea => "AXScrollArea",
        AccessRole::Separator => "AXSplitter",
        AccessRole::Toolbar => "AXToolbar",
    }
}

/// `AXSubrole` string refining [`native_role`], when one exists.
#[must_use]
pub fn native_subrole(role: AccessRole) -> Option<&'static str> {
    match role {
        AccessRole::Switch => Some("AXSwitch"),
        AccessRole::SearchBox => Some("AXSearchField"),
        AccessRole::Tab => Some("AXTabButton"),
        AccessRole::Dialog | AccessRole::AlertDialog => Some("AXApplicationDialog"),
        AccessRole::Status | AccessRole::Alert => Some("AXApplicationStatus"),
        AccessRole::Document => Some("AXDocument"),
        AccessRole::ColumnHeader => Some("AXColumnHeader"),
        AccessRole::TreeItem => Some("AXOutlineRow"),
        _ => None,
    }
}

/// `AXRole` for `node`. A combo box without a text field is a pop-up button on the Mac: VoiceOver
/// asks a combo box for its field, and goes on saying the value from before without one.
#[must_use]
pub fn node_role(node: &AccessibilityNode) -> &'static str {
    if node.is_reading_text() {
        // A group without parts is empty for VoiceOver.
        return "AXTextArea";
    }
    if node.access_role == AccessRole::ComboBox && node.text_selection.is_none() {
        return "AXPopUpButton";
    }
    native_role(node.access_role)
}

/// `AXSubrole` for `node`. A secret is announced as a secure field, which screen readers do not
/// echo and automation knows to leave alone.
#[must_use]
pub fn node_subrole(node: &AccessibilityNode) -> Option<&'static str> {
    let entry = matches!(
        node.access_role,
        AccessRole::TextBox | AccessRole::SearchBox | AccessRole::MultilineTextBox
    );
    if entry && node.states.protected {
        return Some("AXSecureTextField");
    }
    if node.is_reading_text() {
        return None;
    }
    native_subrole(node.access_role)
}

/// `node`'s text and its selection in UTF-16 units, when it exposes both.
#[must_use]
pub fn text_and_selection(node: &AccessibilityNode) -> Option<(&str, std::ops::Range<usize>)> {
    match (&node.value, &node.text_selection) {
        (Some(AccessValue::Text(text)), Some(range)) if !node.states.protected => {
            Some((text, utf8_to_utf16(text, range.clone())?))
        }
        _ => None,
    }
}

/// UTF-8 bytes of `text` for a native range. An end past the text, or inside a surrogate pair,
/// moves to the nearest place before it.
#[must_use]
pub fn text_bytes(text: &str, units: std::ops::Range<usize>) -> std::ops::Range<usize> {
    let count = text.encode_utf16().count();
    let place = |at: usize| {
        let at = at.min(count);
        utf16_to_utf8(text, 0..at)
            .or_else(|| utf16_to_utf8(text, 0..at.saturating_sub(1)))
            .map_or(0, |r| r.end)
    };
    place(units.start)..place(units.end)
}

/// Heading level exposed to VoiceOver, or `None` for non-headings.
///
/// Convention (matches Safari's `AXHeading`): the element's `AXValue` is the level as a number,
/// which VoiceOver speaks as "heading level N"; `accessibilityLevel` repeats it for clients that
/// query the level directly.
#[must_use]
pub fn heading_level(role: AccessRole) -> Option<u8> {
    match role {
        AccessRole::Heading(level) => Some(level.clamp(1, 6)),
        _ => None,
    }
}

/// `NSAccessibilitySortDirection` raw value (`Unknown` 0, `Ascending` 1, `Descending` 2).
#[must_use]
pub const fn native_sort_direction(sort: AccessSort) -> i64 {
    match sort {
        AccessSort::Ascending => 1,
        AccessSort::Descending => 2,
        AccessSort::None | AccessSort::Other => 0,
    }
}

/// Role description for custom roles, from the node's own text or a standard fallback.
#[must_use]
pub fn role_description(role: AccessRole, custom: Option<&str>) -> Option<String> {
    if let Some(text) = custom.filter(|t| !t.trim().is_empty()) {
        return Some(text.to_owned());
    }
    match role {
        AccessRole::Switch => Some("switch".to_owned()),
        AccessRole::Terminal => Some("terminal".to_owned()),
        AccessRole::Heading(_) => Some("heading".to_owned()),
        AccessRole::Tab => Some("tab".to_owned()),
        AccessRole::Alert => Some("alert".to_owned()),
        AccessRole::Status => Some("status".to_owned()),
        AccessRole::ListBoxOption => Some("list item".to_owned()),
        _ => None,
    }
}

/// Selected descendants of a selection container (tab list, list box, table), in order.
#[must_use]
pub fn selected_children(node: &AccessibilityNode) -> Vec<WidgetId> {
    if !matches!(
        node.access_role,
        AccessRole::TabList | AccessRole::ListBox | AccessRole::List | AccessRole::Table
    ) {
        return Vec::new();
    }
    node.children
        .iter()
        .filter(|c| c.states.selected == Some(true))
        .map(|c| c.id)
        .collect()
}

/// Generation-checked registry mapping per-window tokens to native view pointers.
///
/// Elements store a token, never the view pointer. Tokens are never reused, so an element that
/// outlives its window resolves to `None` instead of a dangling (or recycled) view.
#[derive(Debug, Default)]
pub struct ViewTokens {
    next: u64,
    views: HashMap<u64, usize>,
}

impl ViewTokens {
    /// Registers `view`, returning a fresh token.
    pub fn register(&mut self, view: usize) -> u64 {
        self.next += 1;
        self.views.insert(self.next, view);
        self.next
    }
    /// The view for `token` while its window is alive.
    #[must_use]
    pub fn resolve(&self, token: u64) -> Option<usize> {
        self.views.get(&token).copied()
    }
    /// Invalidates `token` forever.
    pub fn unregister(&mut self, token: u64) {
        self.views.remove(&token);
    }
}

thread_local! {
    static TOKENS: std::cell::RefCell<ViewTokens> = std::cell::RefCell::new(ViewTokens::default());
}

/// Maps stable native element slots to node identities.
///
/// A slot is the index stored inside the native element; surviving nodes keep their slot across
/// rebuilds so AT clients holding an element keep addressing the same node.
#[derive(Debug, Default, Clone)]
pub struct ElementRegistry {
    slots: Vec<Option<WidgetId>>,
    index: HashMap<WidgetId, usize>,
}

impl ElementRegistry {
    /// Synchronizes the registry with `tree`, returning the slots that no longer have a node.
    pub fn rebuild(&mut self, tree: &AccessibilityTree) -> Vec<usize> {
        let live: std::collections::HashSet<WidgetId> = tree.iter().map(|n| n.id).collect();
        let mut freed = Vec::new();
        for (slot, id) in self.slots.iter_mut().enumerate() {
            if id.is_some_and(|i| !live.contains(&i)) {
                if let Some(i) = id.take() {
                    self.index.remove(&i);
                }
                freed.push(slot);
            }
        }
        let mut from = 0;
        for node in tree.iter() {
            if self.index.contains_key(&node.id) {
                continue;
            }
            // Slots fill from the front, so each search resumes where the last one ended.
            let free = self.slots[from..].iter().position(Option::is_none);
            let slot = free.map_or(self.slots.len(), |at| from + at);
            if slot == self.slots.len() {
                self.slots.push(None);
            }
            from = slot + 1;
            self.slots[slot] = Some(node.id);
            self.index.insert(node.id, slot);
        }
        freed
    }
    /// Slot for `id`.
    #[must_use]
    pub fn slot(&self, id: WidgetId) -> Option<usize> {
        self.index.get(&id).copied()
    }
    /// Node identity stored in `slot`.
    #[must_use]
    pub fn id(&self, slot: usize) -> Option<WidgetId> {
        self.slots.get(slot).copied().flatten()
    }
    /// Number of slots ever allocated.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }
}

/// Per-window accessibility state: latest snapshot, element cache, and queued notifications.
#[derive(Default)]
pub(super) struct AxState {
    tree: Option<AccessibilityTree>,
    registry: ElementRegistry,
    elements: Vec<Id>,
    /// The columns of tables, which no node stands for.
    columns: HashMap<(WidgetId, usize), Id>,
    pending: Vec<AccessibilityChange>,
    /// Rows of trees that were opened or closed.
    turned: Vec<(WidgetId, bool)>,
    /// What came into the terminal and VoiceOver was not told yet.
    news: Vec<String>,
    scheduled: bool,
    token: u64,
}

impl Drop for AxState {
    fn drop(&mut self) {
        if self.token != 0 {
            TOKENS.with_borrow_mut(|t| t.unregister(self.token));
        }
        let columns = self.columns.drain().map(|(_, element)| element);
        for element in self.elements.drain(..).chain(columns) {
            if !element.is_null() {
                unsafe { msg_void(element, sel("release")) };
            }
        }
    }
}

impl AxState {
    /// Builds the tree when an assistive client first asks. From then on [`Self::update`] keeps
    /// it current.
    fn ensure(&mut self, layout: Option<&LayoutNode>, focused: Option<WidgetId>) {
        if self.tree.is_none() {
            if let Some(layout) = layout {
                let tree = AccessibilityTree::from_layout(layout, focused);
                self.registry.rebuild(&tree);
                self.tree = Some(tree);
            }
        }
    }

    /// Whether an assistive client has asked for the tree.
    pub(super) fn is_live(&self) -> bool {
        self.tree.is_some()
    }

    /// Takes a fresh snapshot, once a client has asked for one: without any, a frame does no
    /// accessibility work. Returns `true` when notifications became pending and a flush must
    /// be scheduled.
    pub(super) fn update(&mut self, layout: &LayoutNode, focused: Option<WidgetId>) -> bool {
        if self.tree.is_none() {
            return false;
        }
        let tree = AccessibilityTree::from_layout(layout, focused);
        if self.tree.as_ref() == Some(&tree) {
            return false;
        }
        if let Some(old) = &self.tree {
            let changes = diff_trees(old, &tree);
            for change in &changes {
                if let AccessibilityChange::Changed { id, .. } = change {
                    let open = |tree: &AccessibilityTree| {
                        let row = tree.find(*id)?;
                        let row = Some(row).filter(|n| n.access_role == AccessRole::TreeItem)?;
                        row.states.expanded
                    };
                    let (was, is) = (open(old), open(&tree));
                    self.turned
                        .extend(is.filter(|_| was != is).map(|is| (*id, is)));
                }
            }
            self.pending.extend(changes);
        }
        for slot in self.registry.rebuild(&tree) {
            if let Some(element) = self.elements.get_mut(slot) {
                if !element.is_null() {
                    unsafe { msg_void(*element, sel("release")) };
                    *element = std::ptr::null_mut();
                }
            }
        }
        let registry = &self.registry;
        self.columns.retain(|(table, _), element| {
            let kept = registry.slot(*table).is_some();
            if !kept {
                unsafe { msg_void(*element, sel("release")) };
            }
            kept
        });
        self.tree = Some(tree);
        let schedule = !self.pending.is_empty() && !self.scheduled;
        self.scheduled |= schedule;
        schedule
    }

    /// The element for column `at` of `table`.
    fn column(&mut self, table: WidgetId, at: usize) -> Id {
        let Some(slot) = self.registry.slot(table) else {
            return std::ptr::null_mut();
        };
        let token = self.token;
        *(self.columns.entry((table, at))).or_insert_with(|| new_element(token, slot, at + 1))
    }

    /// The element for the node `id`.
    fn element(&mut self, view: Id, id: WidgetId) -> Id {
        if self.token == 0 {
            self.token = TOKENS.with_borrow_mut(|t| t.register(view as usize));
        }
        let Some(slot) = self.registry.slot(id) else {
            return std::ptr::null_mut();
        };
        if self.elements.len() < self.registry.capacity() {
            self.elements
                .resize(self.registry.capacity(), std::ptr::null_mut());
        }
        if self.elements[slot].is_null() {
            self.elements[slot] = new_element(self.token, slot, 0);
        }
        self.elements[slot]
    }
}

// ---------------------------------------------------------------------------------------------
// Objective-C runtime
// ---------------------------------------------------------------------------------------------

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(cls: Id);
    fn class_addIvar(
        cls: Id,
        name: *const c_char,
        size: usize,
        alignment: u8,
        types: *const c_char,
    ) -> bool;
    fn class_getInstanceVariable(cls: Id, name: *const c_char) -> *mut c_void;
    fn object_getIvar(obj: Id, ivar: *mut c_void) -> Id;
    fn object_setIvar(obj: Id, ivar: *mut c_void, value: Id);
    fn object_getClass(obj: Id) -> Id;
    fn class_getMethodImplementation(cls: Id, sel: Sel) -> *const c_void;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn NSAccessibilityPostNotification(element: Id, notification: Id);
    fn NSAccessibilityRoleDescription(role: Id, subrole: Id) -> Id;
    fn NSAccessibilityPostNotificationWithUserInfo(element: Id, notification: Id, info: Id);
    static NSAccessibilityFocusedUIElementChangedNotification: Id;
    static NSAccessibilityValueChangedNotification: Id;
    static NSAccessibilitySelectedTextChangedNotification: Id;
    static NSAccessibilityLayoutChangedNotification: Id;
    static NSAccessibilityRowExpandedNotification: Id;
    static NSAccessibilityRowCollapsedNotification: Id;
    static NSAccessibilityAnnouncementRequestedNotification: Id;
    static NSAccessibilityAnnouncementKey: Id;
    static NSAccessibilityPriorityKey: Id;
}

static ELEMENT_CLASS: Once = Once::new();
/// The model action a gated NSAccessibility selector performs, or `None` for selectors that are
/// always allowed (attributes and other non-action methods).
///
/// Elements only advertise an action (for example `AXIncrement`) when their node declares the
/// matching [`AccessActionKind`], so assistive technology never offers a no-op.
pub fn selector_action(selector: &str) -> Option<AccessActionKind> {
    match selector {
        "accessibilityPerformPress" => Some(AccessActionKind::Press),
        "accessibilityPerformIncrement" => Some(AccessActionKind::Increment),
        "accessibilityPerformDecrement" => Some(AccessActionKind::Decrement),
        "accessibilityPerformShowMenu" => Some(AccessActionKind::ShowMenu),
        "setAccessibilityValue:" => Some(AccessActionKind::SetValue),
        "setAccessibilitySelectedText:" => Some(AccessActionKind::SetSelectedText),
        "setAccessibilitySelectedTextRange:"
        | "accessibilitySelectedTextRange"
        | "accessibilityNumberOfCharacters"
        | "accessibilityVisibleCharacterRange"
        | "accessibilityInsertionPointLineNumber"
        | "accessibilityLineForIndex:"
        | "accessibilityRangeForLine:"
        | "accessibilityStringForRange:"
        | "accessibilityAttributedStringForRange:" => Some(AccessActionKind::SetTextSelection),
        "setAccessibilityFocused:" => Some(AccessActionKind::Focus),
        _ => None,
    }
}

/// Whether an element whose node declares `actions` may expose `selector`.
pub fn selector_allowed(selector: &str, actions: &[AccessActionKind]) -> bool {
    if selector == "accessibilitySelectedText" {
        // Read-only text can still be selected, and a secret can only be typed over.
        return [
            AccessActionKind::SetTextSelection,
            AccessActionKind::SetSelectedText,
        ]
        .iter()
        .any(|kind| actions.contains(kind));
    }
    selector_action(selector).is_none_or(|kind| actions.contains(&kind))
}

unsafe extern "C" {
    fn sel_getName(sel: Sel) -> *const c_char;
}

/// Whether `selector` is something `node` has. What it does not have it leaves out: a field that
/// answers "not expanded" is read as "collapsed".
#[must_use]
pub fn selector_applies(selector: &str, node: &AccessibilityNode) -> bool {
    use AccessRole as R;
    let role = node.access_role;
    match selector {
        "isAccessibilityExpanded" => node.states.expanded.is_some() && role != R::TreeItem,
        "isAccessibilityDisclosed" | "setAccessibilityDisclosed:" => {
            role == R::TreeItem && node.states.expanded.is_some()
        }
        "accessibilityDisclosureLevel"
        | "accessibilityDisclosedRows"
        | "accessibilityDisclosedByRow" => role == R::TreeItem,
        "accessibilityIndex" => {
            matches!(role, R::TreeItem | R::Row | R::ListItem | R::ListBoxOption)
        }
        "accessibilityRows"
        | "accessibilityVisibleRows"
        | "accessibilitySelectedRows"
        | "accessibilityRowCount" => matches!(role, R::Tree | R::Table | R::List | R::ListBox),
        "accessibilityColumns" | "accessibilityVisibleColumns" | "accessibilityColumnCount" => {
            role == R::Table
        }
        "accessibilityColumnHeaderUIElements" => matches!(role, R::Table | R::Cell),
        "accessibilityRowIndexRange" | "accessibilityColumnIndexRange" => {
            matches!(role, R::Cell | R::ColumnHeader)
        }
        "accessibilitySortDirection" => node.sort.is_some(),
        "isAccessibilityRequired" => node.states.required,
        "accessibilityMinValue" | "accessibilityMaxValue" => {
            matches!(node.value, Some(AccessValue::Number { .. }))
        }
        _ => true,
    }
}

const VIEW_IVAR: &CStr = c"rustyToken";
const SLOT_IVAR: &CStr = c"rustySlot";
/// 0 for the node in the slot itself, otherwise which column of that table, counted from 1.
const COLUMN_IVAR: &CStr = c"rustyColumn";

const BOOL_GETTER: &CStr = if cfg!(target_arch = "aarch64") {
    c"B@:"
} else {
    c"c@:"
};
const BOOL_SETTER: &CStr = if cfg!(target_arch = "aarch64") {
    c"v@:B"
} else {
    c"v@:c"
};

const SETTABLE: &CStr = if cfg!(target_arch = "aarch64") {
    c"B@:@"
} else {
    c"c@:@"
};
const SELECTOR_ALLOWED: &CStr = if cfg!(target_arch = "aarch64") {
    c"B@::"
} else {
    c"c@::"
};

fn to_bool(value: bool) -> Bool {
    if value { YES } else { NO }
}

unsafe fn send_f64_arg(obj: Id, selector: Sel, value: f64) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, f64) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, selector, value) }
}

unsafe fn number(value: f64) -> Id {
    unsafe { send_f64_arg(cls("NSNumber"), sel("numberWithDouble:"), value) }
}

unsafe fn msg_bool_id(obj: Id, selector: Sel, arg: Id) -> bool {
    let f: unsafe extern "C" fn(Id, Sel, Id) -> Bool =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, selector, arg) != NO }
}

unsafe fn msg_f64_get(obj: Id, selector: Sel) -> f64 {
    let f: unsafe extern "C" fn(Id, Sel) -> f64 =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, selector) }
}

fn ivar(cls: Id, name: &CStr) -> *mut c_void {
    unsafe { class_getInstanceVariable(cls, name.as_ptr()) }
}

fn element_parts(this: Id) -> Option<(Id, usize)> {
    let (token, slot) = unsafe {
        let class = object_getClass(this);
        (
            object_getIvar(this, ivar(class, VIEW_IVAR)) as u64,
            object_getIvar(this, ivar(class, SLOT_IVAR)) as usize,
        )
    };
    // A closed window's token no longer resolves, so a stale element can never reach a view.
    let view = TOKENS.with_borrow(|t| t.resolve(token))? as Id;
    // Defense in depth: the view's current state must still own this token.
    let owned = live(view).is_some_and(|l| l.try_borrow().map_or(true, |s| s.ax.token == token));
    (owned && !view.is_null()).then_some((view, slot))
}

/// Which column of its table `this` stands for.
fn column_of(this: Id) -> Option<usize> {
    let column = unsafe { object_getIvar(this, ivar(object_getClass(this), COLUMN_IVAR)) };
    (column as usize).checked_sub(1)
}

fn new_element(token: u64, slot: usize, column: usize) -> Id {
    register_element_class();
    unsafe {
        let class = cls("RustyGuiAXElement");
        if class.is_null() {
            return std::ptr::null_mut();
        }
        let element = msg_id(msg_id(class, sel("alloc")), sel("init"));
        if element.is_null() {
            return element;
        }
        object_setIvar(element, ivar(class, VIEW_IVAR), token as usize as Id);
        object_setIvar(element, ivar(class, SLOT_IVAR), slot as Id);
        object_setIvar(element, ivar(class, COLUMN_IVAR), column as Id);
        element
    }
}

/// Runs `f` with the node behind `this`, using the cached snapshot. Returns `None` when the
/// window is gone or its state is currently borrowed (callers then report neutral defaults).
fn with_node<R>(
    this: Id,
    f: impl FnOnce(Id, &AccessibilityNode, &AccessibilityTree) -> R,
) -> Option<R> {
    let (view, slot) = element_parts(this)?;
    let live = live(view)?;
    let state = live.try_borrow().ok()?;
    let id = state.ax.registry.id(slot)?;
    let tree = state.ax.tree.as_ref()?;
    let node = tree.find(id)?;
    Some(f(view, node, tree))
}

fn parent_of(node: &AccessibilityNode, id: WidgetId) -> Option<WidgetId> {
    node.children.iter().find_map(|c| {
        if c.id == id {
            Some(node.id)
        } else {
            parent_of(c, id)
        }
    })
}

fn element_for(view: Id, id: WidgetId) -> Id {
    let Some(live) = live(view) else {
        return std::ptr::null_mut();
    };
    let Ok(mut state) = live.try_borrow_mut() else {
        return std::ptr::null_mut();
    };
    state.ax.element(view, id)
}

fn ns_array(items: impl IntoIterator<Item = Id>) -> Id {
    unsafe {
        let array = msg_id(cls("NSMutableArray"), sel("array"));
        for item in items {
            if !item.is_null() {
                msg_void_id(array, sel("addObject:"), item);
            }
        }
        array
    }
}

// --- Element getters --------------------------------------------------------------------------

extern "C" fn el_role(this: Id, _: Sel) -> Id {
    if column_of(this).is_some() {
        return unsafe { nsstring("AXColumn") };
    }
    let role = with_node(this, |_, n, _| node_role(n)).unwrap_or("AXUnknown");
    unsafe { nsstring(role) }
}
extern "C" fn el_subrole(this: Id, _: Sel) -> Id {
    if column_of(this).is_some() {
        return std::ptr::null_mut();
    }
    match with_node(this, |_, n, _| node_subrole(n)).flatten() {
        Some(s) => unsafe { nsstring(s) },
        None => std::ptr::null_mut(),
    }
}
extern "C" fn el_label(this: Id, _: Sel) -> Id {
    let column = column_of(this);
    let label = with_node(this, |_, n, _| match column {
        Some(at) => (TableShape::of(n).headers.get(at)).map_or(String::new(), |h| h.label.clone()),
        None => n.spoken_name().to_owned(),
    });
    let label = label.unwrap_or_default();
    unsafe { nsstring(&label.replace('\0', "")) }
}
/// The element showing the visible label, when it is in the tree.
extern "C" fn el_title_element(this: Id, _: Sel) -> Id {
    let label = with_node(this, |view, n, tree| {
        let label = n.labelled_by.filter(|id| tree.find(*id).is_some());
        label.map(|id| (view, id))
    });
    match label.flatten() {
        Some((view, id)) => element_for(view, id),
        None => std::ptr::null_mut(),
    }
}
extern "C" fn el_help(this: Id, _: Sel) -> Id {
    match with_node(this, |_, n, _| n.description.clone()).flatten() {
        Some(text) => unsafe { nsstring(&text.replace('\0', "")) },
        None => std::ptr::null_mut(),
    }
}
extern "C" fn el_value(this: Id, _: Sel) -> Id {
    enum V {
        Text(String),
        Num(f64),
        None,
    }
    let value = with_node(this, |_, n, _| {
        if let Some(level) = heading_level(n.access_role) {
            return V::Num(f64::from(level));
        }
        if let Some(checked) = n.states.checked {
            return V::Num(match checked {
                Toggled::False => 0.,
                Toggled::True => 1.,
                Toggled::Mixed => 2.,
            });
        }
        match &n.value {
            Some(AccessValue::Number { now, .. }) if now.is_finite() => V::Num(*now),
            Some(v) => V::Text(v.display()),
            None => match (n.access_role, n.states.selected) {
                (AccessRole::Tab | AccessRole::Radio, Some(s)) => V::Num(f64::from(u8::from(s))),
                _ => V::None,
            },
        }
    })
    .unwrap_or(V::None);
    unsafe {
        match value {
            V::Text(t) => nsstring(&t.replace('\0', "")),
            V::Num(n) => number(n),
            V::None => std::ptr::null_mut(),
        }
    }
}
extern "C" fn el_level(this: Id, _: Sel) -> Id {
    match with_node(this, |_, n, _| heading_level(n.access_role)).flatten() {
        Some(level) => unsafe { number(f64::from(level)) },
        None => std::ptr::null_mut(),
    }
}
extern "C" fn el_sort_direction(this: Id, _: Sel) -> i64 {
    with_node(this, |_, n, _| n.sort.map_or(0, native_sort_direction)).unwrap_or(0)
}
extern "C" fn el_role_description(this: Id, cmd: Sel) -> Id {
    let text = with_node(this, |_, n, _| {
        role_description(n.access_role, n.role_description.as_deref())
    });
    match text.flatten().filter(|_| column_of(this).is_none()) {
        Some(t) => unsafe { nsstring(&t.replace('\0', "")) },
        // The system's own word, in the person's language. Without one VoiceOver names no kind.
        None => unsafe {
            NSAccessibilityRoleDescription(el_role(this, cmd), el_subrole(this, cmd))
        },
    }
}
extern "C" fn el_identifier(this: Id, _: Sel) -> Id {
    match with_node(this, |_, n, _| n.identifier.clone()).flatten() {
        Some(t) => unsafe { nsstring(&t.replace('\0', "")) },
        None => std::ptr::null_mut(),
    }
}
extern "C" fn el_placeholder(this: Id, _: Sel) -> Id {
    match with_node(this, |_, n, _| n.placeholder.clone()).flatten() {
        Some(t) => unsafe { nsstring(&t.replace('\0', "")) },
        None => std::ptr::null_mut(),
    }
}
extern "C" fn el_selected_children(this: Id, _: Sel) -> Id {
    let Some((view, ids)) = with_node(this, |view, n, _| (view, selected_children(n))) else {
        return ns_array([]);
    };
    ns_array(ids.into_iter().map(|id| element_for(view, id)))
}
fn range_value(this: Id, max: bool) -> Id {
    let bound = with_node(this, |_, n, _| match n.value {
        Some(AccessValue::Number { min, max: hi, .. }) => Some(if max { hi } else { min }),
        _ => None,
    })
    .flatten();
    match bound {
        Some(v) => unsafe { number(v) },
        None => std::ptr::null_mut(),
    }
}
extern "C" fn el_min(this: Id, _: Sel) -> Id {
    range_value(this, false)
}
extern "C" fn el_max(this: Id, _: Sel) -> Id {
    range_value(this, true)
}
extern "C" fn el_enabled(this: Id, _: Sel) -> Bool {
    to_bool(with_node(this, |_, n, _| !n.states.disabled).unwrap_or(false))
}
extern "C" fn el_focused(this: Id, _: Sel) -> Bool {
    to_bool(with_node(this, |_, n, _| n.focused).unwrap_or(false))
}
extern "C" fn el_selected(this: Id, _: Sel) -> Bool {
    to_bool(with_node(this, |_, n, _| n.states.selected.unwrap_or(false)).unwrap_or(false))
}
extern "C" fn el_expanded(this: Id, _: Sel) -> Bool {
    to_bool(with_node(this, |_, n, _| n.states.expanded.unwrap_or(false)).unwrap_or(false))
}
extern "C" fn el_frame(this: Id, _: Sel) -> NSRect {
    let column = column_of(this);
    with_node(this, |view, n, _| {
        let bounds = column.map(|at| {
            let shape = TableShape::of(n);
            let cells = shape.lines().filter_map(|line| line.get(at));
            let all = cells.map(|cell| cell.bounds).reduce(around);
            all.unwrap_or(n.bounds)
        });
        screen_rect(view, bounds.unwrap_or(n.bounds))
    })
    .unwrap_or(NSRect {
        origin: NSPoint { x: 0., y: 0. },
        size: NSSize {
            width: 0.,
            height: 0.,
        },
    })
}
extern "C" fn el_parent(this: Id, _: Sel) -> Id {
    let column = column_of(this).is_some();
    let Some((view, parent)) = with_node(this, |view, n, tree| {
        let part = shape::rows_of(&tree.root, n.id);
        let parent = part.or_else(|| parent_of(&tree.root, n.id));
        (view, if column { Some(n.id) } else { parent })
    }) else {
        return std::ptr::null_mut();
    };
    match parent {
        Some(id) => element_for(view, id),
        None => view,
    }
}
extern "C" fn el_children(this: Id, _: Sel) -> Id {
    let column = column_of(this);
    let Some((view, ids)) = with_node(this, |view, n, _| (view, parts(n, column))) else {
        return ns_array([]);
    };
    ns_array(ids.into_iter().map(|id| element_for(view, id)))
}

/// The smallest rectangle around `a` and `b`.
fn around(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    let (right, bottom) = (a.right().max(b.right()), a.bottom().max(b.bottom()));
    Rect::new(x, y, right - x, bottom - y)
}

/// What stands inside `n`, or inside `column` of it. The rows of a table or a tree are its own,
/// also when it keeps them in a scrolled part.
fn parts(n: &AccessibilityNode, column: Option<usize>) -> Vec<WidgetId> {
    let ids = |nodes: &[&AccessibilityNode]| nodes.iter().map(|n| n.id).collect::<Vec<_>>();
    match (column, n.access_role) {
        (Some(at), _) => TableShape::of(n)
            .rows
            .iter()
            .filter_map(|(_, cells)| Some(cells.get(at)?.id))
            .collect(),
        (None, AccessRole::Table) => {
            let shape = TableShape::of(n);
            let rows = shape.rows.iter().map(|(row, _)| row.id);
            ids(&shape.headers).into_iter().chain(rows).collect()
        }
        (None, AccessRole::Tree) if !shape::items(n).is_empty() => ids(&shape::items(n)),
        _ => n.children.iter().map(|c| c.id).collect(),
    }
}

// --- Lists, tables and trees ------------------------------------------------------------------

/// The one-based item attributes from AXWebConstants.h. These also work for roles without
/// a row index, such as tabs and menu items, without changing the name or selection value.
#[must_use]
pub fn set_attributes(node: &AccessibilityNode) -> Option<[(&'static str, usize); 2]> {
    let (position, size) = node.place?;
    Some([("AXARIAPosInSet", position), ("AXARIASetSize", size)])
}

// AppKit has no method-based getters for this pair. Add the named attributes to the ones
// AppKit supplies, as with AXScrollToVisible. Read the current snapshot even for a cached row.
extern "C" fn el_attribute_names(this: Id, cmd: Sel) -> Id {
    let base = unsafe {
        let imp = class_getMethodImplementation(cls("NSAccessibilityElement"), cmd);
        let names: unsafe extern "C" fn(Id, Sel) -> Id = std::mem::transmute(imp);
        names(this, cmd)
    };
    let Some(attributes) = item_attributes(this) else {
        return base;
    };
    let names = ns_array(attributes.map(|(key, _)| unsafe { nsstring(key) }));
    if !base.is_null() {
        unsafe { msg_void_id(names, sel("addObjectsFromArray:"), base) };
    }
    names
}

fn item_attributes(this: Id) -> Option<[(&'static str, usize); 2]> {
    if column_of(this).is_some() {
        return None;
    }
    with_node(this, |_, n, _| set_attributes(n)).flatten()
}

extern "C" fn el_attribute_value(this: Id, cmd: Sel, attribute: Id) -> Id {
    if let Some(attributes) = item_attributes(this) {
        let name = string(attribute);
        if let Some((_, value)) = attributes.iter().find(|(key, _)| *key == name) {
            return unsafe { number(*value as f64) };
        }
    }
    unsafe {
        let imp = class_getMethodImplementation(cls("NSAccessibilityElement"), cmd);
        let value: unsafe extern "C" fn(Id, Sel, Id) -> Id = std::mem::transmute(imp);
        value(this, cmd, attribute)
    }
}

fn elements(found: Option<(Id, Vec<WidgetId>)>) -> Id {
    let (view, ids) = found.unwrap_or((std::ptr::null_mut(), Vec::new()));
    ns_array(ids.into_iter().map(|id| element_for(view, id)))
}

fn rows(n: &AccessibilityNode) -> Vec<&AccessibilityNode> {
    use AccessRole as R;
    // Groups can hold the options. Stop at each option so a list inside it keeps its own rows.
    fn options<'a>(node: &'a AccessibilityNode, out: &mut Vec<&'a AccessibilityNode>) {
        for child in &node.children {
            match child.access_role {
                R::ListItem | R::ListBoxOption => out.push(child),
                R::Group | R::ScrollArea => options(child, out),
                _ => {}
            }
        }
    }
    match n.access_role {
        R::Table => TableShape::of(n).rows.iter().map(|(row, _)| *row).collect(),
        R::Tree => shape::items(n),
        R::List | R::ListBox => {
            let mut rows = Vec::new();
            options(n, &mut rows);
            rows
        }
        _ => Vec::new(),
    }
}

extern "C" fn el_rows(this: Id, _: Sel) -> Id {
    elements(with_node(this, |view, n, _| {
        (view, rows(n).iter().map(|row| row.id).collect())
    }))
}
extern "C" fn el_selected_rows(this: Id, _: Sel) -> Id {
    elements(with_node(this, |view, n, _| {
        let mut rows = rows(n);
        rows.retain(|row| row.states.selected == Some(true));
        (view, rows.iter().map(|row| row.id).collect())
    }))
}
/// The full AXRowCount, even when the list only lays out the rows in view.
#[must_use]
pub fn row_count(node: &AccessibilityNode) -> usize {
    let rows = rows(node);
    rows.iter()
        .find_map(|row| row.place.map(|(_, total)| total))
        .unwrap_or(rows.len())
}
extern "C" fn el_row_count(this: Id, _: Sel) -> isize {
    with_node(this, |_, n, _| row_count(n)).unwrap_or(0) as isize
}
extern "C" fn el_columns(this: Id, _: Sel) -> Id {
    let Some((view, id, count)) =
        with_node(this, |view, n, _| (view, n.id, TableShape::of(n).columns()))
    else {
        return ns_array([]);
    };
    let Some(live) = live(view) else {
        return ns_array([]);
    };
    let Ok(mut state) = live.try_borrow_mut() else {
        return ns_array([]);
    };
    ns_array(
        (0..count)
            .map(|at| state.ax.column(id, at))
            .collect::<Vec<_>>(),
    )
}
extern "C" fn el_column_count(this: Id, _: Sel) -> isize {
    with_node(this, |_, n, _| TableShape::of(n).columns()).unwrap_or(0) as isize
}
/// The names of the columns, for a cell the one of its own.
extern "C" fn el_headers(this: Id, _: Sel) -> Id {
    elements(with_node(this, |view, n, tree| {
        if n.access_role == AccessRole::Cell {
            let header = shape::table_of(&tree.root, n.id).and_then(|table| {
                let shape = TableShape::of(table);
                let (_, at) = shape.place(n.id)?;
                Some(shape.headers.get(at)?.id)
            });
            return (view, header.into_iter().collect());
        }
        (
            view,
            TableShape::of(n).headers.iter().map(|h| h.id).collect(),
        )
    }))
}
extern "C" fn el_header(this: Id, _: Sel) -> Id {
    let Some(at) = column_of(this) else {
        return std::ptr::null_mut();
    };
    let found = with_node(this, |view, n, _| {
        let id = TableShape::of(n).headers.get(at)?.id;
        Some((view, id))
    });
    (found.flatten()).map_or(std::ptr::null_mut(), |(view, id)| element_for(view, id))
}
/// The zero-based AXIndex of a row in its list, table or outline.
#[must_use]
pub fn row_index(n: &AccessibilityNode, tree: &AccessibilityTree) -> Option<usize> {
    if !selector_applies("accessibilityIndex", n) {
        return None;
    }
    if let Some((place, _)) = n.place {
        return place.checked_sub(1);
    }
    let index_in = |list: &AccessibilityNode| rows(list).iter().position(|row| row.id == n.id);
    match n.access_role {
        AccessRole::ListItem | AccessRole::ListBoxOption => tree
            .iter()
            .filter(|node| matches!(node.access_role, AccessRole::List | AccessRole::ListBox))
            .find_map(index_in),
        _ => index_in(tree.find(shape::rows_of(&tree.root, n.id)?)?),
    }
}
extern "C" fn el_index(this: Id, _: Sel) -> isize {
    column_of(this)
        .or_else(|| with_node(this, |_, n, tree| row_index(n, tree)).flatten())
        .unwrap_or(0) as isize
}
/// Row and column of a cell, without the names of the columns.
fn cell_place(this: Id) -> Option<(usize, usize)> {
    with_node(this, |_, n, tree| {
        let table = TableShape::of(shape::table_of(&tree.root, n.id)?);
        let at = |cells: &[&AccessibilityNode]| cells.iter().position(|c| c.id == n.id);
        if let Some(column) = at(&table.headers) {
            return Some((0, column));
        }
        let found = table.rows.iter().enumerate();
        found.into_iter().find_map(|(y, (row, cells))| {
            let y = row.place.map_or(y, |(place, _)| place.saturating_sub(1));
            Some((y, at(cells)?))
        })
    })
    .flatten()
}
extern "C" fn el_row_range(this: Id, _: Sel) -> NativeRange {
    cell_place(this).map_or(NativeRange::NONE, |(row, _)| (row..row + 1).into())
}
extern "C" fn el_column_range(this: Id, _: Sel) -> NativeRange {
    cell_place(this).map_or(NativeRange::NONE, |(_, column)| (column..column + 1).into())
}
extern "C" fn el_disclosure_level(this: Id, _: Sel) -> isize {
    let level = with_node(this, |_, n, _| n.level.unwrap_or(1).saturating_sub(1));
    level.unwrap_or(0) as isize
}
/// The rows right under this one, or the one it is under.
fn related_rows(this: Id, below: bool) -> Option<(Id, Vec<WidgetId>)> {
    with_node(this, |view, n, tree| {
        let list = tree.find(shape::rows_of(&tree.root, n.id)?)?;
        let rows = shape::items(list);
        let at = rows.iter().position(|row| row.id == n.id)?;
        let level = n.level?;
        let deeper = |row: &&&AccessibilityNode| row.level > Some(level);
        let found: Vec<_> = if below {
            let inside = rows[at + 1..].iter().take_while(deeper);
            let next = inside.filter(|row| row.level == Some(level + 1));
            next.map(|row| row.id).collect()
        } else {
            let above = rows[..at].iter().rev();
            let mut above = above.filter(|row| row.level < Some(level));
            above.next().map(|row| row.id).into_iter().collect()
        };
        Some((view, found))
    })
    .flatten()
}
extern "C" fn el_disclosed_rows(this: Id, _: Sel) -> Id {
    elements(related_rows(this, true))
}
extern "C" fn el_disclosed_by(this: Id, _: Sel) -> Id {
    let found = related_rows(this, false).and_then(|(view, ids)| Some((view, *ids.first()?)));
    found.map_or(std::ptr::null_mut(), |(view, id)| element_for(view, id))
}
extern "C" fn el_set_disclosed(this: Id, _: Sel, open: Bool) {
    let open = open != NO;
    if with_node(this, |_, n, _| n.states.expanded) == Some(Some(!open)) {
        perform(
            this,
            if open {
                AccessAction::Expand
            } else {
                AccessAction::Collapse
            },
        );
    }
}
extern "C" fn el_required(this: Id, _: Sel) -> Bool {
    to_bool(with_node(this, |_, n, _| n.states.required).unwrap_or(false))
}

// --- Element actions --------------------------------------------------------------------------

fn perform(this: Id, action: AccessAction) -> Bool {
    let Some((view, slot)) = element_parts(this) else {
        return NO;
    };
    let target = live(view).and_then(|l| l.try_borrow().ok()?.ax.registry.id(slot));
    match target {
        Some(id) => to_bool(dispatch_live_action(view, id, &action)),
        None => NO,
    }
}
extern "C" fn el_press(this: Id, _: Sel) -> Bool {
    perform(this, AccessAction::Press)
}
extern "C" fn el_increment(this: Id, _: Sel) -> Bool {
    perform(this, AccessAction::Increment)
}
extern "C" fn el_decrement(this: Id, _: Sel) -> Bool {
    perform(this, AccessAction::Decrement)
}
extern "C" fn el_show_menu(this: Id, _: Sel) -> Bool {
    perform(this, AccessAction::ShowMenu)
}
/// What VoiceOver does with an element it goes to, so that a person who sees a little follows it.
const SCROLL_TO_VISIBLE: &str = "AXScrollToVisible";

/// The newer way to offer actions, a method for each, has none for scrolling. AppKit adds the names
/// of the older way to them when an element says that it has both.
extern "C" fn el_yes(_: Id, _: Sel) -> Bool {
    YES
}
extern "C" fn el_action_names(this: Id, _: Sel) -> Id {
    let shows = with_node(this, |_, n, _| n.can_be_shown()).unwrap_or(false);
    let shows = shows && column_of(this).is_none();
    ns_array(shows.then(|| unsafe { nsstring(SCROLL_TO_VISIBLE) }))
}
extern "C" fn el_perform_action(this: Id, _: Sel, action: Id) {
    if string(action) == SCROLL_TO_VISIBLE {
        perform(this, AccessAction::ScrollIntoView);
    }
}
extern "C" fn el_set_focused(this: Id, _: Sel, focused: Bool) {
    if focused != NO {
        perform(this, AccessAction::Focus);
    }
}
extern "C" fn el_set_value(this: Id, _: Sel, value: Id) {
    if value.is_null() {
        return;
    }
    let action = unsafe {
        if is_text(value) {
            AccessAction::SetValueText(string(value))
        } else if msg_bool_id(value, sel("isKindOfClass:"), cls("NSNumber")) {
            AccessAction::SetValueNumber(msg_f64_get(value, sel("doubleValue")))
        } else {
            return;
        }
    };
    perform(this, action);
}

fn is_text(value: Id) -> bool {
    ["NSString", "NSAttributedString"]
        .iter()
        .any(|class| unsafe { msg_bool_id(value, sel("isKindOfClass:"), cls(class)) })
}
extern "C" fn el_set_selected_text(this: Id, _: Sel, value: Id) {
    if !value.is_null() && is_text(value) {
        perform(this, AccessAction::SetSelectedText(string(value)));
    }
}
extern "C" fn el_set_selected_range(this: Id, _: Sel, range: NativeRange) {
    let bytes = with_node(this, |_, n, _| {
        let (text, _) = text_and_selection(n)?;
        Some(text_bytes(text, range.units()?))
    });
    if let Some(bytes) = bytes.flatten() {
        perform(this, AccessAction::SetTextSelection(bytes));
    }
}

// --- Text -------------------------------------------------------------------------------------

/// Runs `f` with the text of `this` and its selection in UTF-16 units.
fn with_text<R>(this: Id, f: impl FnOnce(&str, std::ops::Range<usize>) -> R) -> Option<R> {
    with_node(this, |_, n, _| text_and_selection(n).map(|(t, s)| f(t, s))).flatten()
}
extern "C" fn el_selected_text(this: Id, _: Sel) -> Id {
    match with_text(this, |text, units| text[text_bytes(text, units)].to_owned()) {
        Some(text) => unsafe { nsstring(&text.replace('\0', "")) },
        None => std::ptr::null_mut(),
    }
}
extern "C" fn el_selected_range(this: Id, _: Sel) -> NativeRange {
    with_text(this, |_, units| units.into()).unwrap_or(NativeRange::NONE)
}
extern "C" fn el_character_count(this: Id, _: Sel) -> isize {
    with_text(this, |text, _| text.encode_utf16().count() as isize).unwrap_or(0)
}
extern "C" fn el_visible_range(this: Id, cmd: Sel) -> NativeRange {
    (0..el_character_count(this, cmd).max(0) as usize).into()
}
/// The line `at` is in, counted from 0, and the UTF-16 units of line `line`. A line is what ends
/// with a line break, so a wrapped one is read as a whole.
fn line_of(text: &str, at: usize) -> usize {
    text.encode_utf16().take(at).filter(|&u| u == 0x0A).count()
}
fn units_of_line(text: &str, line: usize) -> Option<std::ops::Range<usize>> {
    let mut start = 0;
    for (n, part) in text.split_inclusive('\n').enumerate() {
        let end = start + part.encode_utf16().count();
        if n == line {
            return Some(start..end);
        }
        start = end;
    }
    (line == line_of(text, start)).then_some(start..start)
}
extern "C" fn el_caret_line(this: Id, _: Sel) -> isize {
    with_text(this, |text, units| line_of(text, units.start)).unwrap_or(0) as isize
}
extern "C" fn el_line_for_index(this: Id, _: Sel, at: isize) -> isize {
    with_text(this, |text, _| line_of(text, at.max(0) as usize)).unwrap_or(0) as isize
}
extern "C" fn el_range_for_line(this: Id, _: Sel, line: isize) -> NativeRange {
    with_text(this, |text, _| units_of_line(text, line.max(0) as usize))
        .flatten()
        .map_or(NativeRange::NONE, Into::into)
}
extern "C" fn el_string_for_range(this: Id, _: Sel, range: NativeRange) -> Id {
    let part = with_text(this, |text, _| {
        Some(text[text_bytes(text, range.units()?)].to_owned())
    });
    match part.flatten() {
        Some(text) => unsafe { nsstring(&text.replace('\0', "")) },
        None => std::ptr::null_mut(),
    }
}

/// The text of a range with its misspelled words marked, which a reader says.
extern "C" fn el_attributed_string_for_range(this: Id, cmd: Sel, range: NativeRange) -> Id {
    let text = el_string_for_range(this, cmd, range);
    if text.is_null() {
        return text;
    }
    let wrong = with_node(this, |_, n, _| {
        let (text, _) = text_and_selection(n)?;
        let asked = range.units()?;
        let words = n.misspelled.iter().filter_map(|word| {
            let units = crate::input::utf8_to_utf16(text, word.range.clone())?;
            let (from, to) = (units.start.max(asked.start), units.end.min(asked.end));
            (from < to).then(|| from - asked.start..to - asked.start)
        });
        Some(words.collect::<Vec<_>>())
    });
    // SAFETY: the types are those of the methods of `NSMutableAttributedString`.
    unsafe {
        let made = msg_id(cls("NSMutableAttributedString"), sel("alloc"));
        let init: unsafe extern "C" fn(Id, Sel, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let made = init(made, sel("initWithString:"), text);
        let made = msg_id(made, sel("autorelease"));
        let mark: unsafe extern "C" fn(Id, Sel, Id, Id, NativeRange) =
            std::mem::transmute(objc_msgSend as *const c_void);
        let number: unsafe extern "C" fn(Id, Sel, Bool) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let yes = number(cls("NSNumber"), sel("numberWithBool:"), YES);
        for part in wrong.flatten().unwrap_or_default() {
            // `NSAccessibilityMisspelledTextAttribute`, and that the person can see it.
            for name in ["AXMisspelled", "AXMarkedMisspelled"] {
                let name = nsstring(name);
                let part = part.clone().into();
                mark(made, sel("addAttribute:value:range:"), name, yes, part);
            }
        }
        made
    }
}

extern "C" fn el_selector_allowed(this: Id, _: Sel, selector: Sel) -> Bool {
    if selector.is_null() {
        return NO;
    }
    // SAFETY: the runtime keeps the name of a selector, with its zero byte, for ever.
    let name = unsafe { CStr::from_ptr(sel_getName(selector)) };
    let Ok(name) = name.to_str() else {
        return YES;
    };
    if column_of(this).is_some() {
        return to_bool(matches!(
            name,
            "accessibilityRole"
                | "accessibilityRoleDescription"
                | "accessibilityLabel"
                | "accessibilityFrame"
                | "accessibilityParent"
                | "accessibilityChildren"
                | "accessibilityChildrenInNavigationOrder"
                | "accessibilityRows"
                | "accessibilityVisibleRows"
                | "accessibilityHeader"
                | "accessibilityIndex"
        ));
    }
    if name == "accessibilityHeader" {
        return NO;
    }
    if selector_action(name).is_none() && name != "accessibilitySelectedText" {
        return to_bool(with_node(this, |_, n, _| selector_applies(name, n)).unwrap_or(true));
    }
    // What a program prints can be read by the letter, though nobody can select in it from here.
    let reads = !name.starts_with("set") && selector_action(name).is_none_or(is_text_read);
    to_bool(
        with_node(this, |_, n, _| {
            reads && text_and_selection(n).is_some() || selector_allowed(name, &n.actions)
        })
        .unwrap_or(false),
    )
}

/// Whether the getters behind `kind` only read text.
fn is_text_read(kind: AccessActionKind) -> bool {
    kind == AccessActionKind::SetTextSelection
}

/// The setter behind an attribute that not every element lets a client change.
fn attribute_setter(attribute: &str) -> Option<&'static str> {
    match attribute {
        "AXValue" => Some("setAccessibilityValue:"),
        "AXSelectedText" => Some("setAccessibilitySelectedText:"),
        "AXSelectedTextRange" => Some("setAccessibilitySelectedTextRange:"),
        _ => None,
    }
}

/// AppKit calls every attribute with a setter settable. Answering for the text attributes tells
/// a client which writes are refused. The write itself still reports success, as AppKit only
/// learns of a failure from an exception, which must not unwind through Rust.
extern "C" fn el_settable(this: Id, cmd: Sel, attribute: Id) -> Bool {
    if let Some(setter) = attribute_setter(&string(attribute)) {
        return to_bool(
            with_node(this, |_, n, _| selector_allowed(setter, &n.actions)).unwrap_or(false),
        );
    }
    unsafe {
        let base = class_getMethodImplementation(cls("NSAccessibilityElement"), cmd);
        let base: unsafe extern "C" fn(Id, Sel, Id) -> Bool = std::mem::transmute(base);
        base(this, cmd, attribute)
    }
}

fn register_element_class() {
    ELEMENT_CLASS.call_once(|| unsafe {
        let class = objc_allocateClassPair(
            cls("NSAccessibilityElement"),
            c"RustyGuiAXElement".as_ptr(),
            0,
        );
        if class.is_null() {
            return;
        }
        let pointer = std::mem::size_of::<*mut c_void>();
        class_addIvar(class, VIEW_IVAR.as_ptr(), pointer, 3, c"^v".as_ptr());
        class_addIvar(class, SLOT_IVAR.as_ptr(), pointer, 3, c"^v".as_ptr());
        class_addIvar(class, COLUMN_IVAR.as_ptr(), pointer, 3, c"^v".as_ptr());
        let rect_getter = c"{CGRect={CGPoint=dd}{CGSize=dd}}@:";
        for (name, imp, types) in [
            ("accessibilityRole", el_role as *const c_void, c"@@:"),
            ("accessibilitySubrole", el_subrole as *const c_void, c"@@:"),
            ("accessibilityLabel", el_label as *const c_void, c"@@:"),
            (
                "accessibilityTitleUIElement",
                el_title_element as *const c_void,
                c"@@:",
            ),
            ("accessibilityHelp", el_help as *const c_void, c"@@:"),
            ("accessibilityLevel", el_level as *const c_void, c"@@:"),
            (
                "accessibilitySortDirection",
                el_sort_direction as *const c_void,
                c"q@:",
            ),
            (
                "accessibilityRoleDescription",
                el_role_description as *const c_void,
                c"@@:",
            ),
            (
                "accessibilityIdentifier",
                el_identifier as *const c_void,
                c"@@:",
            ),
            (
                "accessibilityPlaceholderValue",
                el_placeholder as *const c_void,
                c"@@:",
            ),
            (
                "accessibilitySelectedChildren",
                el_selected_children as *const c_void,
                c"@@:",
            ),
            ("accessibilityValue", el_value as *const c_void, c"@@:"),
            ("accessibilityMinValue", el_min as *const c_void, c"@@:"),
            ("accessibilityMaxValue", el_max as *const c_void, c"@@:"),
            (
                "isAccessibilityEnabled",
                el_enabled as *const c_void,
                BOOL_GETTER,
            ),
            (
                "isAccessibilityFocused",
                el_focused as *const c_void,
                BOOL_GETTER,
            ),
            (
                "isAccessibilitySelected",
                el_selected as *const c_void,
                BOOL_GETTER,
            ),
            (
                "isAccessibilityExpanded",
                el_expanded as *const c_void,
                BOOL_GETTER,
            ),
            ("accessibilityRows", el_rows as *const c_void, c"@@:"),
            ("accessibilityVisibleRows", el_rows as *const c_void, c"@@:"),
            (
                "accessibilitySelectedRows",
                el_selected_rows as *const c_void,
                c"@@:",
            ),
            (
                "accessibilityRowCount",
                el_row_count as *const c_void,
                c"q@:",
            ),
            ("accessibilityColumns", el_columns as *const c_void, c"@@:"),
            (
                "accessibilityVisibleColumns",
                el_columns as *const c_void,
                c"@@:",
            ),
            (
                "accessibilityColumnCount",
                el_column_count as *const c_void,
                c"q@:",
            ),
            (
                "accessibilityColumnHeaderUIElements",
                el_headers as *const c_void,
                c"@@:",
            ),
            ("accessibilityHeader", el_header as *const c_void, c"@@:"),
            ("accessibilityIndex", el_index as *const c_void, c"q@:"),
            (
                "accessibilityRowIndexRange",
                el_row_range as *const c_void,
                c"{_NSRange=QQ}@:",
            ),
            (
                "accessibilityColumnIndexRange",
                el_column_range as *const c_void,
                c"{_NSRange=QQ}@:",
            ),
            (
                "accessibilityDisclosureLevel",
                el_disclosure_level as *const c_void,
                c"q@:",
            ),
            (
                "accessibilityDisclosedRows",
                el_disclosed_rows as *const c_void,
                c"@@:",
            ),
            (
                "accessibilityDisclosedByRow",
                el_disclosed_by as *const c_void,
                c"@@:",
            ),
            (
                "isAccessibilityDisclosed",
                el_expanded as *const c_void,
                BOOL_GETTER,
            ),
            (
                "setAccessibilityDisclosed:",
                el_set_disclosed as *const c_void,
                BOOL_SETTER,
            ),
            (
                "isAccessibilityRequired",
                el_required as *const c_void,
                BOOL_GETTER,
            ),
            ("accessibilityFrame", el_frame as *const c_void, rect_getter),
            ("accessibilityParent", el_parent as *const c_void, c"@@:"),
            (
                "accessibilityChildren",
                el_children as *const c_void,
                c"@@:",
            ),
            // Without it VoiceOver goes by what is higher up, from a sidebar into the page beside
            // it and back with every step.
            (
                "accessibilityChildrenInNavigationOrder",
                el_children as *const c_void,
                c"@@:",
            ),
            (
                "accessibilityPerformPress",
                el_press as *const c_void,
                BOOL_GETTER,
            ),
            (
                "accessibilityPerformIncrement",
                el_increment as *const c_void,
                BOOL_GETTER,
            ),
            (
                "accessibilityPerformDecrement",
                el_decrement as *const c_void,
                BOOL_GETTER,
            ),
            (
                "accessibilityPerformShowMenu",
                el_show_menu as *const c_void,
                BOOL_GETTER,
            ),
            (
                "accessibilitySupportsOverriddenAttributes",
                el_yes as *const c_void,
                BOOL_GETTER,
            ),
            (
                "accessibilityAttributeNames",
                el_attribute_names as *const c_void,
                c"@@:",
            ),
            (
                "accessibilityAttributeValue:",
                el_attribute_value as *const c_void,
                c"@@:@",
            ),
            (
                "accessibilityActionNames",
                el_action_names as *const c_void,
                c"@@:",
            ),
            (
                "accessibilityPerformAction:",
                el_perform_action as *const c_void,
                c"v@:@",
            ),
            (
                "setAccessibilityFocused:",
                el_set_focused as *const c_void,
                BOOL_SETTER,
            ),
            (
                "setAccessibilityValue:",
                el_set_value as *const c_void,
                c"v@:@",
            ),
            (
                "setAccessibilitySelectedText:",
                el_set_selected_text as *const c_void,
                c"v@:@",
            ),
            (
                "setAccessibilitySelectedTextRange:",
                el_set_selected_range as *const c_void,
                c"v@:{_NSRange=QQ}",
            ),
            (
                "accessibilitySelectedText",
                el_selected_text as *const c_void,
                c"@@:",
            ),
            (
                "accessibilitySelectedTextRange",
                el_selected_range as *const c_void,
                c"{_NSRange=QQ}@:",
            ),
            (
                "accessibilityVisibleCharacterRange",
                el_visible_range as *const c_void,
                c"{_NSRange=QQ}@:",
            ),
            (
                "accessibilityNumberOfCharacters",
                el_character_count as *const c_void,
                c"q@:",
            ),
            (
                "accessibilityInsertionPointLineNumber",
                el_caret_line as *const c_void,
                c"q@:",
            ),
            (
                "accessibilityLineForIndex:",
                el_line_for_index as *const c_void,
                c"q@:q",
            ),
            (
                "accessibilityRangeForLine:",
                el_range_for_line as *const c_void,
                c"{_NSRange=QQ}@:q",
            ),
            (
                "accessibilityStringForRange:",
                el_string_for_range as *const c_void,
                c"@@:{_NSRange=QQ}",
            ),
            (
                "accessibilityAttributedStringForRange:",
                el_attributed_string_for_range as *const c_void,
                c"@@:{_NSRange=QQ}",
            ),
            (
                "accessibilityIsAttributeSettable:",
                el_settable as *const c_void,
                SETTABLE,
            ),
            (
                "isAccessibilitySelectorAllowed:",
                el_selector_allowed as *const c_void,
                SELECTOR_ALLOWED,
            ),
        ] {
            class_addMethod(class, sel(name), imp, types.as_ptr());
        }
        objc_registerClassPair(class);
    });
}

// --- View integration -------------------------------------------------------------------------

pub(super) fn register(view: Id) {
    unsafe {
        class_addMethod(
            view,
            sel("accessibilityChildren"),
            view_children as *const c_void,
            c"@@:".as_ptr(),
        );
        class_addMethod(
            view,
            sel("accessibilityChildrenInNavigationOrder"),
            view_children as *const c_void,
            c"@@:".as_ptr(),
        );
        class_addMethod(
            view,
            sel("accessibilityFocusedUIElement"),
            view_focused as *const c_void,
            c"@@:".as_ptr(),
        );
        class_addMethod(
            view,
            sel("rustyAxFlush:"),
            flush as *const c_void,
            c"v@:@".as_ptr(),
        );
        class_addMethod(
            view,
            sel("rustyAxNews:"),
            tell_news as *const c_void,
            c"v@:@".as_ptr(),
        );
    }
}

extern "C" fn view_children(view: Id, _: Sel) -> Id {
    let Some(live) = live(view) else {
        return ns_array([]);
    };
    let root = {
        let Ok(mut state) = live.try_borrow_mut() else {
            return ns_array([]);
        };
        let focused = state.reading_focus();
        let LiveState { ax, window, .. } = &mut *state;
        ax.ensure(window.layout.as_ref(), focused);
        let id = state.ax.tree.as_ref().map(|t| t.root.id);
        id.map(|id| state.ax.element(view, id))
    };
    ns_array(root)
}

extern "C" fn view_focused(view: Id, _: Sel) -> Id {
    let Some(live) = live(view) else {
        return std::ptr::null_mut();
    };
    let Ok(mut state) = live.try_borrow_mut() else {
        return std::ptr::null_mut();
    };
    let focused = state.reading_focus();
    let LiveState { ax, window, .. } = &mut *state;
    ax.ensure(window.layout.as_ref(), focused);
    let focused = state
        .ax
        .tree
        .as_ref()
        .and_then(|t| t.focused().map(|n| n.id));
    match focused {
        Some(id) => state.ax.element(view, id),
        None => std::ptr::null_mut(),
    }
}

/// Queues a call to [`flush`] on the next run-loop turn, after the caller's borrow is released.
pub(super) fn schedule_flush(view: Id) {
    call_later(view, "rustyAxFlush:", 0.);
}

fn call_later(view: Id, selector: &str, seconds: f64) {
    unsafe {
        let f: unsafe extern "C" fn(Id, Sel, Sel, Id, f64) =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(
            view,
            sel("performSelector:withObject:afterDelay:"),
            sel(selector),
            std::ptr::null_mut(),
            seconds,
        );
    }
}

/// How long the output of a program is gathered, in seconds. Told line by line, VoiceOver would
/// start anew with each of them.
const NEWS_PAUSE: f64 = 0.25;
/// How many lines of it are read at most, the newest ones.
const NEWS_LINES: usize = 20;

extern "C" fn tell_news(view: Id, _: Sel, _: Id) {
    let Some(live) = live(view) else { return };
    let news = {
        let Ok(mut state) = live.try_borrow_mut() else {
            call_later(view, "rustyAxNews:", NEWS_PAUSE);
            return;
        };
        std::mem::take(&mut state.ax.news).join("\n")
    };
    let lines: Vec<_> = news.lines().collect();
    let newest = &lines[lines.len().saturating_sub(NEWS_LINES)..];
    unsafe { announce(view, &newest.join("\n"), LivePoliteness::Polite) };
}

/// Lets VoiceOver say `text`. It takes that from a window, not from one of its elements.
unsafe fn announce(view: Id, text: &str, politeness: LivePoliteness) {
    unsafe {
        let window = msg_id(view, sel("window"));
        let info = msg_id(cls("NSMutableDictionary"), sel("dictionary"));
        let set: unsafe extern "C" fn(Id, Sel, Id, Id) =
            std::mem::transmute(objc_msgSend as *const c_void);
        set(
            info,
            sel("setObject:forKey:"),
            nsstring(&text.replace('\0', "")),
            NSAccessibilityAnnouncementKey,
        );
        // NSAccessibilityPriorityHigh = 90, Medium = 50.
        let priority = if politeness == LivePoliteness::Assertive {
            90.
        } else {
            50.
        };
        set(
            info,
            sel("setObject:forKey:"),
            number(priority),
            NSAccessibilityPriorityKey,
        );
        NSAccessibilityPostNotificationWithUserInfo(
            if window.is_null() { view } else { window },
            NSAccessibilityAnnouncementRequestedNotification,
            info,
        );
    }
}

enum Post {
    Turned(Id, bool),
    Focus(Id),
    Value(Id),
    Selection(Id),
    Layout,
    Announce(String, LivePoliteness),
}

extern "C" fn flush(view: Id, _: Sel, _: Id) {
    let Some(live) = live(view) else { return };
    let posts: Vec<Post> = {
        let Ok(mut state) = live.try_borrow_mut() else {
            // Still busy: try again on the next turn.
            schedule_flush(view);
            return;
        };
        state.ax.scheduled = false;
        let changes = std::mem::take(&mut state.ax.pending);
        let mut posts = Vec::new();
        let mut layout = false;
        for change in changes {
            match change {
                AccessibilityChange::Created { .. } | AccessibilityChange::Removed { .. } => {
                    layout = true;
                }
                AccessibilityChange::Changed { id, changes } => {
                    if changes.contains(&NodeChange::Children)
                        || changes.contains(&NodeChange::Role)
                    {
                        layout = true;
                    }
                    let value = changes.contains(&NodeChange::Value)
                        || changes.contains(&NodeChange::States);
                    let selection = changes.contains(&NodeChange::TextSelection);
                    if value || selection {
                        let element = state.ax.element(view, id);
                        if !element.is_null() {
                            posts.extend(value.then_some(Post::Value(element)));
                            posts.extend(selection.then_some(Post::Selection(element)));
                        }
                    }
                }
                AccessibilityChange::FocusMoved { to, .. } => {
                    let element = to.map_or(view, |id| state.ax.element(view, id));
                    posts.push(Post::Focus(if element.is_null() { view } else { element }));
                }
                AccessibilityChange::Announcement {
                    id,
                    text,
                    politeness,
                } => {
                    let node = state.ax.tree.as_ref().and_then(|tree| tree.find(id));
                    if node.is_some_and(|n| n.access_role == AccessRole::Terminal) {
                        if state.ax.news.is_empty() {
                            call_later(view, "rustyAxNews:", NEWS_PAUSE);
                        }
                        state.ax.news.push(text);
                    } else {
                        posts.push(Post::Announce(text, politeness));
                    }
                }
            }
        }
        if layout {
            posts.push(Post::Layout);
        }
        for (id, open) in std::mem::take(&mut state.ax.turned) {
            let row = state.ax.element(view, id);
            posts.extend((!row.is_null()).then_some(Post::Turned(row, open)));
        }
        // What VoiceOver hears of an element it is not at yet it takes for old news, and then says
        // the value from before when the focus comes back.
        posts.sort_by_key(|post| !matches!(post, Post::Focus(_)));
        posts
    };
    for post in posts {
        unsafe {
            match post {
                Post::Focus(el) => {
                    NSAccessibilityPostNotification(
                        el,
                        NSAccessibilityFocusedUIElementChangedNotification,
                    );
                }
                Post::Turned(row, open) => {
                    let news = if open {
                        NSAccessibilityRowExpandedNotification
                    } else {
                        NSAccessibilityRowCollapsedNotification
                    };
                    NSAccessibilityPostNotification(row, news);
                }
                Post::Value(el) => {
                    NSAccessibilityPostNotification(el, NSAccessibilityValueChangedNotification);
                }
                Post::Selection(el) => {
                    NSAccessibilityPostNotification(
                        el,
                        NSAccessibilitySelectedTextChangedNotification,
                    );
                }
                Post::Layout => {
                    NSAccessibilityPostNotification(view, NSAccessibilityLayoutChangedNotification);
                }
                Post::Announce(text, politeness) => announce(view, &text, politeness),
            }
        }
    }
}
