//! Pure mapping tables from the platform-neutral accessibility model to AT-SPI2 constants.
//!
//! Role numbers follow `AtspiRole`, state bit positions follow `AtspiStateType`; both are part
//! of the stable AT-SPI D-Bus protocol.
use crate::accessibility::{AccessActionKind, AccessRole, AccessibilityNode, Toggled};

/// `AtspiRole` values used by this adapter.
pub mod role {
    /// `ATSPI_ROLE_ALERT`
    pub const ALERT: u32 = 2;
    /// `ATSPI_ROLE_CHECK_BOX`
    pub const CHECK_BOX: u32 = 7;
    /// `ATSPI_ROLE_COLUMN_HEADER`
    pub const COLUMN_HEADER: u32 = 10;
    /// `ATSPI_ROLE_COMBO_BOX`
    pub const COMBO_BOX: u32 = 11;
    /// `ATSPI_ROLE_DIALOG`
    pub const DIALOG: u32 = 16;
    /// `ATSPI_ROLE_FRAME`
    pub const FRAME: u32 = 23;
    /// `ATSPI_ROLE_IMAGE`
    pub const IMAGE: u32 = 27;
    /// `ATSPI_ROLE_LABEL`
    pub const LABEL: u32 = 29;
    /// `ATSPI_ROLE_LIST`
    pub const LIST: u32 = 31;
    /// `ATSPI_ROLE_LIST_ITEM`
    pub const LIST_ITEM: u32 = 32;
    /// `ATSPI_ROLE_MENU_BAR`
    pub const MENU_BAR: u32 = 34;
    /// `ATSPI_ROLE_MENU_ITEM`
    pub const MENU_ITEM: u32 = 35;
    /// `ATSPI_ROLE_PAGE_TAB`
    pub const PAGE_TAB: u32 = 37;
    /// `ATSPI_ROLE_PAGE_TAB_LIST`
    pub const PAGE_TAB_LIST: u32 = 38;
    /// `ATSPI_ROLE_PASSWORD_TEXT`
    pub const PASSWORD_TEXT: u32 = 40;
    /// `ATSPI_ROLE_PANEL`
    pub const PANEL: u32 = 39;
    /// `ATSPI_ROLE_POPUP_MENU`
    pub const POPUP_MENU: u32 = 41;
    /// `ATSPI_ROLE_PROGRESS_BAR`
    pub const PROGRESS_BAR: u32 = 42;
    /// `ATSPI_ROLE_PUSH_BUTTON`
    pub const PUSH_BUTTON: u32 = 43;
    /// `ATSPI_ROLE_RADIO_BUTTON`
    pub const RADIO_BUTTON: u32 = 44;
    /// `ATSPI_ROLE_SCROLL_PANE`
    pub const SCROLL_PANE: u32 = 49;
    /// `ATSPI_ROLE_SEPARATOR`
    pub const SEPARATOR: u32 = 50;
    /// `ATSPI_ROLE_SLIDER`
    pub const SLIDER: u32 = 51;
    /// `ATSPI_ROLE_STATUS_BAR`
    pub const STATUS_BAR: u32 = 54;
    /// `ATSPI_ROLE_TABLE`
    pub const TABLE: u32 = 55;
    /// `ATSPI_ROLE_TABLE_CELL`
    pub const TABLE_CELL: u32 = 56;
    /// `ATSPI_ROLE_TERMINAL`
    pub const TERMINAL: u32 = 60;
    /// `ATSPI_ROLE_TEXT`
    pub const TEXT: u32 = 61;
    /// `ATSPI_ROLE_TOGGLE_BUTTON`
    pub const TOGGLE_BUTTON: u32 = 62;
    /// `ATSPI_ROLE_TOOL_BAR`
    pub const TOOL_BAR: u32 = 63;
    /// `ATSPI_ROLE_TOOL_TIP`
    pub const TOOL_TIP: u32 = 64;
    /// `ATSPI_ROLE_TREE`
    pub const TREE: u32 = 65;
    /// `ATSPI_ROLE_APPLICATION`
    pub const APPLICATION: u32 = 75;
    /// `ATSPI_ROLE_ENTRY`
    pub const ENTRY: u32 = 79;
    /// `ATSPI_ROLE_DOCUMENT_FRAME`
    pub const DOCUMENT_FRAME: u32 = 82;
    /// `ATSPI_ROLE_HEADING`
    pub const HEADING: u32 = 83;
    /// `ATSPI_ROLE_LINK`
    pub const LINK: u32 = 88;
    /// `ATSPI_ROLE_TABLE_ROW`
    pub const TABLE_ROW: u32 = 90;
    /// `ATSPI_ROLE_TREE_ITEM`
    pub const TREE_ITEM: u32 = 91;
    /// `ATSPI_ROLE_LIST_BOX`
    pub const LIST_BOX: u32 = 98;
    /// `ATSPI_ROLE_GROUPING`
    pub const GROUPING: u32 = 99;
    /// `ATSPI_ROLE_ARTICLE`
    pub const ARTICLE: u32 = 109;
    /// `ATSPI_ROLE_LANDMARK`
    pub const LANDMARK: u32 = 110;
}

/// `AtspiStateType` bit positions.
pub mod state {
    /// ACTIVE
    pub const ACTIVE: u32 = 1;
    /// CHECKED
    pub const CHECKED: u32 = 4;
    /// COLLAPSED
    pub const COLLAPSED: u32 = 5;
    /// EDITABLE
    pub const EDITABLE: u32 = 7;
    /// ENABLED
    pub const ENABLED: u32 = 8;
    /// EXPANDABLE
    pub const EXPANDABLE: u32 = 9;
    /// EXPANDED
    pub const EXPANDED: u32 = 10;
    /// FOCUSABLE
    pub const FOCUSABLE: u32 = 11;
    /// FOCUSED
    pub const FOCUSED: u32 = 12;
    /// MODAL
    pub const MODAL: u32 = 16;
    /// MULTI_LINE
    pub const MULTI_LINE: u32 = 17;
    /// OPAQUE
    pub const OPAQUE: u32 = 19;
    /// PRESSED
    pub const PRESSED: u32 = 20;
    /// SELECTABLE
    pub const SELECTABLE: u32 = 22;
    /// SELECTED
    pub const SELECTED: u32 = 23;
    /// SENSITIVE
    pub const SENSITIVE: u32 = 24;
    /// SHOWING
    pub const SHOWING: u32 = 25;
    /// SINGLE_LINE
    pub const SINGLE_LINE: u32 = 26;
    /// VISIBLE
    pub const VISIBLE: u32 = 30;
    /// INDETERMINATE
    pub const INDETERMINATE: u32 = 32;
    /// REQUIRED
    pub const REQUIRED: u32 = 33;
    /// INVALID_ENTRY
    pub const INVALID_ENTRY: u32 = 36;
    /// CHECKABLE
    pub const CHECKABLE: u32 = 41;
    /// HAS_POPUP
    pub const HAS_POPUP: u32 = 42;
    /// READ_ONLY
    pub const READ_ONLY: u32 = 43;
}

/// AT-SPI role for `role`. Roles without a dedicated entry (including groups and any role added
/// to the model later) map to `PANEL`, the generic container.
#[must_use]
pub fn atspi_role(role: AccessRole) -> u32 {
    use AccessRole as R;
    match role {
        R::StaticText => self::role::LABEL,
        R::Heading(_) => self::role::HEADING,
        R::Button => self::role::PUSH_BUTTON,
        R::Checkbox => self::role::CHECK_BOX,
        R::Switch => self::role::TOGGLE_BUTTON,
        R::Radio => self::role::RADIO_BUTTON,
        R::RadioGroup => self::role::GROUPING,
        R::Slider => self::role::SLIDER,
        R::TextBox | R::SearchBox => self::role::ENTRY,
        R::MultilineTextBox => self::role::TEXT,
        R::ComboBox => self::role::COMBO_BOX,
        R::ListBox => self::role::LIST_BOX,
        R::List => self::role::LIST,
        R::ListBoxOption | R::ListItem => self::role::LIST_ITEM,
        R::Menu => self::role::POPUP_MENU,
        R::MenuBar => self::role::MENU_BAR,
        R::MenuItem => self::role::MENU_ITEM,
        R::TabList => self::role::PAGE_TAB_LIST,
        R::Tab => self::role::PAGE_TAB,
        R::Dialog => self::role::DIALOG,
        R::AlertDialog | R::Alert => self::role::ALERT,
        R::Tooltip => self::role::TOOL_TIP,
        R::Table => self::role::TABLE,
        R::Row => self::role::TABLE_ROW,
        R::Cell => self::role::TABLE_CELL,
        R::ColumnHeader => self::role::COLUMN_HEADER,
        R::Tree => self::role::TREE,
        R::TreeItem => self::role::TREE_ITEM,
        R::ProgressBar => self::role::PROGRESS_BAR,
        R::Link => self::role::LINK,
        R::Image => self::role::IMAGE,
        R::ScrollArea => self::role::SCROLL_PANE,
        R::Status => self::role::STATUS_BAR,
        R::Terminal => self::role::TERMINAL,
        // Not a document frame: Orca takes that for a web page and keeps the letters a person
        // types there for itself. Of a panel it says the description twice.
        R::Document => self::role::SCROLL_PANE,
        R::Separator => self::role::SEPARATOR,
        R::Toolbar => self::role::TOOL_BAR,
        _ => self::role::PANEL,
    }
}

/// Whether `node` is a button for the place one is at, such as the open screen in a sidebar.
pub(super) fn is_current(node: &AccessibilityNode) -> bool {
    node.access_role == AccessRole::Button && node.states.selected == Some(true)
}

/// AT-SPI role for `node` below `parent`. Whenever the keyboard enters a panel, Orca reads all the
/// text in it, which is right for a few settings and not for a page of answers. So the group around
/// a document is a landmark and one inside of it an article: they say their name.
#[must_use]
pub fn node_role(node: &AccessibilityNode, parent: Option<AccessRole>) -> u32 {
    fn holds_document(node: &AccessibilityNode) -> bool {
        node.children.iter().any(|c| match c.access_role {
            AccessRole::Document => true,
            AccessRole::Group if !c.label.is_empty() => false,
            _ => holds_document(c),
        })
    }
    let named = node.access_role == AccessRole::Group && !node.label.is_empty();
    if node.states.protected {
        role::PASSWORD_TEXT
    } else if node.is_reading_text() {
        role::TEXT
    } else if named && parent == Some(AccessRole::Document) {
        role::ARTICLE
    } else if named && parent.is_some() && holds_document(node) {
        role::LANDMARK
    } else {
        atspi_role(node.access_role)
    }
}

/// Non-localized AT-SPI role name (`GetRoleName`), as produced by `atspi_role_get_name`.
#[must_use]
pub fn role_name(role: u32) -> &'static str {
    match role {
        self::role::ALERT => "alert",
        self::role::ARTICLE => "article",
        self::role::LANDMARK => "landmark",
        self::role::CHECK_BOX => "check box",
        self::role::COLUMN_HEADER => "column header",
        self::role::COMBO_BOX => "combo box",
        self::role::DIALOG => "dialog",
        self::role::FRAME => "frame",
        self::role::IMAGE => "image",
        self::role::LABEL => "label",
        self::role::LIST => "list",
        self::role::LIST_ITEM => "list item",
        self::role::MENU_BAR => "menu bar",
        self::role::MENU_ITEM => "menu item",
        self::role::PASSWORD_TEXT => "password text",
        self::role::PAGE_TAB => "page tab",
        self::role::PAGE_TAB_LIST => "page tab list",
        self::role::GROUPING => "grouping",
        self::role::PANEL => "panel",
        self::role::POPUP_MENU => "popup menu",
        self::role::PROGRESS_BAR => "progress bar",
        self::role::PUSH_BUTTON => "push button",
        self::role::RADIO_BUTTON => "radio button",
        self::role::SCROLL_PANE => "scroll pane",
        self::role::SEPARATOR => "separator",
        self::role::SLIDER => "slider",
        self::role::STATUS_BAR => "status bar",
        self::role::TABLE => "table",
        self::role::TABLE_CELL => "table cell",
        self::role::TERMINAL => "terminal",
        self::role::TEXT => "text",
        self::role::TOGGLE_BUTTON => "toggle button",
        self::role::TOOL_BAR => "tool bar",
        self::role::TOOL_TIP => "tool tip",
        self::role::TREE => "tree",
        self::role::APPLICATION => "application",
        self::role::ENTRY => "entry",
        self::role::DOCUMENT_FRAME => "document frame",
        self::role::HEADING => "heading",
        self::role::LINK => "link",
        self::role::TABLE_ROW => "table row",
        self::role::TREE_ITEM => "tree item",
        self::role::LIST_BOX => "list box",
        _ => "unknown",
    }
}

/// Lower-case hyphenated state name used as the `detail` of `StateChanged` signals.
#[must_use]
pub fn state_name(bit: u32) -> &'static str {
    match bit {
        state::ACTIVE => "active",
        state::CHECKED => "checked",
        state::COLLAPSED => "collapsed",
        state::EDITABLE => "editable",
        state::ENABLED => "enabled",
        state::EXPANDABLE => "expandable",
        state::EXPANDED => "expanded",
        state::FOCUSABLE => "focusable",
        state::FOCUSED => "focused",
        state::MODAL => "modal",
        state::MULTI_LINE => "multi-line",
        state::OPAQUE => "opaque",
        state::PRESSED => "pressed",
        state::SELECTABLE => "selectable",
        state::SELECTED => "selected",
        state::SENSITIVE => "sensitive",
        state::SHOWING => "showing",
        state::SINGLE_LINE => "single-line",
        state::VISIBLE => "visible",
        state::INDETERMINATE => "indeterminate",
        state::REQUIRED => "required",
        state::INVALID_ENTRY => "invalid-entry",
        state::CHECKABLE => "checkable",
        state::HAS_POPUP => "has-popup",
        state::READ_ONLY => "read-only",
        _ => "invalid",
    }
}

/// The full state set of `node` as a 64-bit mask (bit *n* = `AtspiStateType` *n*).
#[must_use]
pub fn state_bits(node: &AccessibilityNode) -> u64 {
    let mut bits = 0u64;
    let mut set = |b: u32, on: bool| {
        if on {
            bits |= 1u64 << b;
        }
    };
    let s = &node.states;
    let text_input = matches!(
        node.access_role,
        AccessRole::TextBox | AccessRole::SearchBox | AccessRole::MultilineTextBox
    );
    set(state::ENABLED, !s.disabled);
    set(state::SENSITIVE, !s.disabled);
    set(state::SHOWING, true);
    set(state::VISIBLE, true);
    set(state::OPAQUE, true);
    set(
        state::FOCUSABLE,
        !s.disabled && node.actions.contains(&AccessActionKind::Focus),
    );
    set(state::FOCUSED, node.focused);
    set(state::CHECKABLE, s.checked.is_some());
    set(state::CHECKED, s.checked == Some(Toggled::True));
    set(state::INDETERMINATE, s.checked == Some(Toggled::Mixed));
    set(state::PRESSED, s.pressed == Some(Toggled::True));
    set(state::SELECTABLE, s.selected.is_some());
    set(state::SELECTED, s.selected == Some(true));
    set(state::EXPANDABLE, s.expanded.is_some());
    set(state::EXPANDED, s.expanded == Some(true));
    set(state::COLLAPSED, s.expanded == Some(false));
    set(state::EDITABLE, text_input && !s.read_only && !s.disabled);
    set(state::READ_ONLY, s.read_only);
    set(state::REQUIRED, s.required);
    set(state::INVALID_ENTRY, s.invalid);
    set(
        state::SINGLE_LINE,
        matches!(
            node.access_role,
            AccessRole::TextBox | AccessRole::SearchBox
        ),
    );
    set(
        state::MULTI_LINE,
        node.access_role == AccessRole::MultilineTextBox,
    );
    set(
        state::MODAL,
        matches!(
            node.access_role,
            AccessRole::Dialog | AccessRole::AlertDialog
        ),
    );
    set(state::HAS_POPUP, node.access_role == AccessRole::ComboBox);
    // Orca says what is current only of what is active.
    set(state::ACTIVE, is_current(node));
    bits
}

/// Splits a mask into the two little-endian `u32` words of `GetState`'s `au` reply.
#[must_use]
pub fn state_words(bits: u64) -> [u32; 2] {
    [bits as u32, (bits >> 32) as u32]
}

/// `(atspi action name, model action)` pairs exposed through `org.a11y.atspi.Action`, in the
/// order advertised.
pub const ACTION_NAMES: [(&str, AccessActionKind); 6] = [
    ("click", AccessActionKind::Press),
    ("increment", AccessActionKind::Increment),
    ("decrement", AccessActionKind::Decrement),
    ("expand", AccessActionKind::Expand),
    ("collapse", AccessActionKind::Collapse),
    ("menu", AccessActionKind::ShowMenu),
];

/// The AT-SPI actions `node` exposes, in index order.
#[must_use]
pub fn node_actions(node: &AccessibilityNode) -> Vec<(&'static str, AccessActionKind)> {
    if node.states.disabled {
        return Vec::new();
    }
    ACTION_NAMES
        .iter()
        .filter(|(_, kind)| node.supports(*kind))
        .copied()
        .collect()
}
