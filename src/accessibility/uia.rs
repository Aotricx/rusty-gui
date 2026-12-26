//! Platform-independent mapping from the accessibility model to Windows UI Automation (UIA).
//!
//! Everything in this module is pure data and logic: it compiles and is unit-tested on every
//! operating system. The COM objects, FFI, and message-loop integration that consume it live in
//! `platform::windows_accessibility` and only compile on Windows.
//!
//! The module answers these questions without touching any OS API:
//!
//! * which `UIA_ControlTypeId` an [`AccessRole`] maps to ([`control_type()`]),
//! * which control patterns a node exposes ([`patterns_for`]) and which model action each
//!   pattern method performs ([`invoke_action`], [`range_set_action`], …),
//! * the value of each UIA property ([`property_value`]),
//! * how provider navigation and hit testing walk the tree ([`navigate`], [`hit_test`]),
//! * which UIA events a tree change raises ([`events_for`]),
//! * how stable runtime ids, automation ids and screen rectangles are encoded.
//!
//! Numeric constants follow `UIAutomationClient.h`.
use super::diff::{AccessibilityChange, NodeChange, diff_trees};
use super::model::{
    AccessAction, AccessActionKind, AccessRole, AccessValue, LivePoliteness, Toggled,
};
use super::tree::{AccessibilityNode, AccessibilityTree};
use crate::{Point, Rect, WidgetId};

/// `UIA_ControlTypeId` values.
pub mod control_type {
    /// `UIA_ButtonControlTypeId`.
    pub const BUTTON: i32 = 50000;
    /// `UIA_CheckBoxControlTypeId`.
    pub const CHECK_BOX: i32 = 50002;
    /// `UIA_ComboBoxControlTypeId`.
    pub const COMBO_BOX: i32 = 50003;
    /// `UIA_EditControlTypeId`.
    pub const EDIT: i32 = 50004;
    /// `UIA_HyperlinkControlTypeId`.
    pub const HYPERLINK: i32 = 50005;
    /// `UIA_ImageControlTypeId`.
    pub const IMAGE: i32 = 50006;
    /// `UIA_ListItemControlTypeId`.
    pub const LIST_ITEM: i32 = 50007;
    /// `UIA_ListControlTypeId`.
    pub const LIST: i32 = 50008;
    /// `UIA_MenuControlTypeId`.
    pub const MENU: i32 = 50009;
    /// `UIA_MenuBarControlTypeId`.
    pub const MENU_BAR: i32 = 50010;
    /// `UIA_MenuItemControlTypeId`.
    pub const MENU_ITEM: i32 = 50011;
    /// `UIA_ProgressBarControlTypeId`.
    pub const PROGRESS_BAR: i32 = 50012;
    /// `UIA_RadioButtonControlTypeId`.
    pub const RADIO_BUTTON: i32 = 50013;
    /// `UIA_SliderControlTypeId`.
    pub const SLIDER: i32 = 50015;
    /// `UIA_TabControlTypeId`.
    pub const TAB: i32 = 50018;
    /// `UIA_TabItemControlTypeId`.
    pub const TAB_ITEM: i32 = 50019;
    /// `UIA_TextControlTypeId`.
    pub const TEXT: i32 = 50020;
    /// `UIA_ToolBarControlTypeId`.
    pub const TOOL_BAR: i32 = 50021;
    /// `UIA_ToolTipControlTypeId`.
    pub const TOOL_TIP: i32 = 50022;
    /// `UIA_TreeControlTypeId`.
    pub const TREE: i32 = 50023;
    /// `UIA_TreeItemControlTypeId`.
    pub const TREE_ITEM: i32 = 50024;
    /// `UIA_CustomControlTypeId`.
    pub const CUSTOM: i32 = 50025;
    /// `UIA_GroupControlTypeId`.
    pub const GROUP: i32 = 50026;
    /// `UIA_DataItemControlTypeId`.
    pub const DATA_ITEM: i32 = 50029;
    /// `UIA_DocumentControlTypeId`.
    pub const DOCUMENT: i32 = 50030;
    /// `UIA_WindowControlTypeId`.
    pub const WINDOW: i32 = 50032;
    /// `UIA_PaneControlTypeId`.
    pub const PANE: i32 = 50033;
    /// `UIA_HeaderItemControlTypeId`.
    pub const HEADER_ITEM: i32 = 50035;
    /// `UIA_TableControlTypeId`.
    pub const TABLE: i32 = 50036;
    /// `UIA_SeparatorControlTypeId`.
    pub const SEPARATOR: i32 = 50038;
}

/// `UIA_PatternId` values.
pub mod pattern {
    /// `UIA_InvokePatternId`.
    pub const INVOKE: i32 = 10000;
    /// `UIA_ValuePatternId`.
    pub const VALUE: i32 = 10002;
    /// `UIA_RangeValuePatternId`.
    pub const RANGE_VALUE: i32 = 10003;
    /// `UIA_ExpandCollapsePatternId`.
    pub const EXPAND_COLLAPSE: i32 = 10005;
    /// `UIA_GridPatternId`.
    pub const GRID: i32 = 10006;
    /// `UIA_GridItemPatternId`.
    pub const GRID_ITEM: i32 = 10007;
    /// `UIA_TablePatternId`.
    pub const TABLE: i32 = 10012;
    /// `UIA_TableItemPatternId`.
    pub const TABLE_ITEM: i32 = 10013;
    /// `UIA_TextPatternId`.
    pub const TEXT: i32 = 10014;
    /// `UIA_SelectionItemPatternId`.
    pub const SELECTION_ITEM: i32 = 10010;
    /// `UIA_TogglePatternId`.
    pub const TOGGLE: i32 = 10015;
    /// `UIA_ScrollItemPatternId`.
    pub const SCROLL_ITEM: i32 = 10017;
}

/// `UIA_PropertyId` values.
pub mod property {
    /// `UIA_ControlTypePropertyId`.
    pub const CONTROL_TYPE: i32 = 30003;
    /// `UIA_LocalizedControlTypePropertyId`.
    pub const LOCALIZED_CONTROL_TYPE: i32 = 30004;
    /// `UIA_NamePropertyId`.
    pub const NAME: i32 = 30005;
    /// `UIA_AcceleratorKeyPropertyId`.
    pub const ACCELERATOR_KEY: i32 = 30006;
    /// `UIA_HasKeyboardFocusPropertyId`.
    pub const HAS_KEYBOARD_FOCUS: i32 = 30008;
    /// `UIA_IsKeyboardFocusablePropertyId`.
    pub const IS_KEYBOARD_FOCUSABLE: i32 = 30009;
    /// `UIA_IsEnabledPropertyId`.
    pub const IS_ENABLED: i32 = 30010;
    /// `UIA_AutomationIdPropertyId`.
    pub const AUTOMATION_ID: i32 = 30011;
    /// `UIA_HelpTextPropertyId`.
    pub const HELP_TEXT: i32 = 30013;
    /// `UIA_IsControlElementPropertyId`.
    pub const IS_CONTROL_ELEMENT: i32 = 30016;
    /// `UIA_IsContentElementPropertyId`.
    pub const IS_CONTENT_ELEMENT: i32 = 30017;
    /// `UIA_IsPasswordPropertyId`.
    pub const IS_PASSWORD: i32 = 30019;
    /// `UIA_IsOffscreenPropertyId`.
    pub const IS_OFFSCREEN: i32 = 30022;
    /// `UIA_FrameworkIdPropertyId`.
    pub const FRAMEWORK_ID: i32 = 30024;
    /// `UIA_LabeledByPropertyId`. Its value is an element, so the provider answers it.
    pub const LABELED_BY: i32 = 30018;
    /// `UIA_IsRequiredForFormPropertyId`.
    pub const IS_REQUIRED_FOR_FORM: i32 = 30025;
    /// `UIA_ValueValuePropertyId`.
    pub const VALUE_VALUE: i32 = 30045;
    /// `UIA_RangeValueValuePropertyId`.
    pub const RANGE_VALUE_VALUE: i32 = 30047;
    /// `UIA_ExpandCollapseExpandCollapseStatePropertyId`.
    pub const EXPAND_COLLAPSE_STATE: i32 = 30070;
    /// `UIA_SelectionItemIsSelectedPropertyId`.
    pub const SELECTION_ITEM_IS_SELECTED: i32 = 30079;
    /// `UIA_ToggleToggleStatePropertyId`.
    pub const TOGGLE_STATE: i32 = 30086;
    /// `UIA_LiveSettingPropertyId`.
    pub const LIVE_SETTING: i32 = 30135;
    /// `UIA_PositionInSetPropertyId`.
    pub const POSITION_IN_SET: i32 = 30152;
    /// `UIA_SizeOfSetPropertyId`.
    pub const SIZE_OF_SET: i32 = 30153;
    /// `UIA_LevelPropertyId`.
    pub const LEVEL: i32 = 30154;
    /// `UIA_HeadingLevelPropertyId`.
    pub const HEADING_LEVEL: i32 = 30173;
}

/// `UIA_EventId` values.
pub mod event {
    /// `UIA_StructureChangedEventId`.
    pub const STRUCTURE_CHANGED: i32 = 20002;
    /// `UIA_AutomationFocusChangedEventId`.
    pub const FOCUS_CHANGED: i32 = 20005;
    /// `UIA_Text_TextSelectionChangedEventId`.
    pub const TEXT_SELECTION_CHANGED: i32 = 20014;
    /// `UIA_Text_TextChangedEventId`.
    pub const TEXT_CHANGED: i32 = 20015;
    /// `UIA_LiveRegionChangedEventId`.
    pub const LIVE_REGION_CHANGED: i32 = 20024;
}

/// `ProviderOptions_ServerSideProvider`.
pub const PROVIDER_OPTIONS_SERVER_SIDE: i32 = 0x2;
/// `ProviderOptions_UseComThreading`.
pub const PROVIDER_OPTIONS_USE_COM_THREADING: i32 = 0x20;
/// Options every provider declares: a server-side provider whose calls are marshaled to the
/// thread that created it (the window thread that pumps messages).
pub const PROVIDER_OPTIONS: i32 = PROVIDER_OPTIONS_SERVER_SIDE | PROVIDER_OPTIONS_USE_COM_THREADING;

/// `UiaAppendRuntimeId`: first runtime-id element telling UIA to prepend the host window's id.
pub const UIA_APPEND_RUNTIME_ID: i32 = 3;
/// `UiaRootObjectId`, the `WM_GETOBJECT` object id requesting the UIA root provider.
pub const UIA_ROOT_OBJECT_ID: i32 = -25;

/// `HRESULT` for success.
pub const S_OK: i32 = 0;
/// `E_INVALIDARG`.
pub const E_INVALIDARG: i32 = 0x8007_0057_u32 as i32;
/// `UIA_E_ELEMENTNOTENABLED`.
pub const UIA_E_ELEMENTNOTENABLED: i32 = 0x8004_0200_u32 as i32;
/// `UIA_E_ELEMENTNOTAVAILABLE`.
pub const UIA_E_ELEMENTNOTAVAILABLE: i32 = 0x8004_0201_u32 as i32;
/// `UIA_E_NOTSUPPORTED`.
pub const UIA_E_NOTSUPPORTED: i32 = 0x8004_0204_u32 as i32;

/// Why a provider call cannot be honored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiaError {
    /// The element no longer exists in the current tree.
    ElementNotAvailable,
    /// The element is disabled or read-only.
    ElementNotEnabled,
    /// The element does not support the requested pattern or operation.
    NotSupported,
    /// An argument was out of range.
    InvalidArg,
}

impl UiaError {
    /// The `HRESULT` UIA expects for this failure.
    #[must_use]
    pub const fn hresult(self) -> i32 {
        match self {
            Self::ElementNotAvailable => UIA_E_ELEMENTNOTAVAILABLE,
            Self::ElementNotEnabled => UIA_E_ELEMENTNOTENABLED,
            Self::NotSupported => UIA_E_NOTSUPPORTED,
            Self::InvalidArg => E_INVALIDARG,
        }
    }
}

/// `ToggleState` values.
#[must_use]
pub const fn toggle_state(state: Toggled) -> i32 {
    match state {
        Toggled::False => 0,
        Toggled::True => 1,
        Toggled::Mixed => 2,
    }
}

/// `ExpandCollapseState` for a node's `expanded` flag: `Collapsed = 0`, `Expanded = 1`.
#[must_use]
pub const fn expand_collapse_state(expanded: bool) -> i32 {
    if expanded { 1 } else { 0 }
}

/// UIA control type for `role`.
#[must_use]
pub fn control_type(role: AccessRole) -> i32 {
    use AccessRole as R;
    use control_type as c;
    if matches!(role, R::Button | R::Switch) {
        c::BUTTON
    } else if matches!(role, R::Checkbox) {
        c::CHECK_BOX
    } else if matches!(role, R::Radio) {
        c::RADIO_BUTTON
    } else if matches!(role, R::Slider) {
        c::SLIDER
    } else if matches!(role, R::TextBox | R::MultilineTextBox | R::SearchBox) {
        c::EDIT
    } else if matches!(role, R::ComboBox) {
        c::COMBO_BOX
    } else if matches!(role, R::ListBox | R::List) {
        c::LIST
    } else if matches!(role, R::ListBoxOption | R::ListItem) {
        c::LIST_ITEM
    } else if matches!(role, R::Menu) {
        c::MENU
    } else if matches!(role, R::MenuBar) {
        c::MENU_BAR
    } else if matches!(role, R::MenuItem) {
        c::MENU_ITEM
    } else if matches!(role, R::TabList) {
        c::TAB
    } else if matches!(role, R::Tab) {
        c::TAB_ITEM
    } else if matches!(role, R::Dialog | R::AlertDialog) {
        c::WINDOW
    } else if matches!(role, R::TabPanel | R::ScrollArea) {
        c::PANE
    } else if matches!(role, R::Tooltip) {
        c::TOOL_TIP
    } else if matches!(role, R::Table) {
        c::TABLE
    } else if matches!(role, R::Row) {
        c::DATA_ITEM
    } else if matches!(role, R::ColumnHeader) {
        c::HEADER_ITEM
    } else if matches!(role, R::Tree) {
        c::TREE
    } else if matches!(role, R::TreeItem) {
        c::TREE_ITEM
    } else if matches!(role, R::ProgressBar) {
        c::PROGRESS_BAR
    } else if matches!(role, R::Link) {
        c::HYPERLINK
    } else if matches!(role, R::Image) {
        c::IMAGE
    } else if matches!(role, R::StaticText | R::Heading(_) | R::Status | R::Alert) {
        c::TEXT
    } else if matches!(role, R::Document) {
        c::DOCUMENT
    } else if matches!(role, R::Separator) {
        c::SEPARATOR
    } else if matches!(role, R::Toolbar) {
        c::TOOL_BAR
    } else if matches!(role, R::Group | R::RadioGroup) {
        c::GROUP
    } else {
        // Cell, Terminal, and any role without a closer native control type.
        c::CUSTOM
    }
}

/// Human-readable control type for roles whose UIA control type is a stand-in.
///
/// UIA derives the localized control type from the control type when this property is absent, so
/// only roles where that would mislead (a switch is a `Button`, a heading is `Text`, …) return a
/// string.
#[must_use]
pub fn localized_control_type(role: AccessRole) -> Option<&'static str> {
    use AccessRole as R;
    if matches!(role, R::Switch) {
        Some("switch")
    } else if matches!(role, R::Heading(_)) {
        Some("heading")
    } else if matches!(role, R::SearchBox) {
        Some("search box")
    } else if matches!(role, R::MultilineTextBox) {
        Some("multiline text box")
    } else if matches!(role, R::Cell) {
        Some("cell")
    } else if matches!(role, R::Terminal) {
        Some("terminal")
    } else if matches!(role, R::Alert) {
        Some("alert")
    } else if matches!(role, R::Status) {
        Some("status")
    } else if matches!(role, R::TabPanel) {
        Some("tab panel")
    } else if matches!(role, R::ScrollArea) {
        Some("scroll area")
    } else if matches!(role, R::AlertDialog) {
        Some("alert dialog")
    } else if matches!(role, R::Dialog) {
        Some("dialog")
    } else {
        None
    }
}

/// Which UIA control patterns a node exposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PatternSet {
    /// `IInvokeProvider`.
    pub invoke: bool,
    /// `IToggleProvider`.
    pub toggle: bool,
    /// `IRangeValueProvider`.
    pub range_value: bool,
    /// `IValueProvider`.
    pub value: bool,
    /// `IExpandCollapseProvider`.
    pub expand_collapse: bool,
    /// `ISelectionItemProvider`.
    pub selection_item: bool,
    /// `IScrollItemProvider`.
    pub scroll_item: bool,
    /// `ITextProvider`: words that are read by the letter, word and line.
    pub text: bool,
    /// `IGridProvider` and `ITableProvider`.
    pub table: bool,
    /// `IGridItemProvider` and `ITableItemProvider`.
    pub table_item: bool,
}

impl PatternSet {
    /// Whether the pattern with UIA id `pattern_id` is available.
    #[must_use]
    pub fn contains(&self, pattern_id: i32) -> bool {
        match pattern_id {
            pattern::INVOKE => self.invoke,
            pattern::TOGGLE => self.toggle,
            pattern::RANGE_VALUE => self.range_value,
            pattern::VALUE => self.value,
            pattern::EXPAND_COLLAPSE => self.expand_collapse,
            pattern::SELECTION_ITEM => self.selection_item,
            pattern::SCROLL_ITEM => self.scroll_item,
            pattern::TEXT => self.text,
            pattern::GRID | pattern::TABLE => self.table,
            pattern::GRID_ITEM | pattern::TABLE_ITEM => self.table_item,
            _ => false,
        }
    }

    /// UIA ids of every available pattern.
    #[must_use]
    pub fn ids(&self) -> Vec<i32> {
        [
            pattern::INVOKE,
            pattern::VALUE,
            pattern::RANGE_VALUE,
            pattern::EXPAND_COLLAPSE,
            pattern::SELECTION_ITEM,
            pattern::TOGGLE,
            pattern::SCROLL_ITEM,
            pattern::TEXT,
            pattern::GRID,
            pattern::TABLE,
            pattern::GRID_ITEM,
            pattern::TABLE_ITEM,
        ]
        .into_iter()
        .filter(|id| self.contains(*id))
        .collect()
    }
}

fn is_text_input(role: AccessRole) -> bool {
    matches!(
        role,
        AccessRole::TextBox
            | AccessRole::MultilineTextBox
            | AccessRole::SearchBox
            | AccessRole::ComboBox
    )
}

/// The words of `node` when a reader can go through them by the letter, word and line. Those of a
/// secret are told to nobody.
pub(crate) fn text_content(node: &AccessibilityNode) -> Option<&str> {
    let screen = node.access_role == AccessRole::Terminal || node.is_reading_text();
    if node.states.protected || !(screen || node.text_selection.is_some()) {
        return None;
    }
    match &node.value {
        Some(AccessValue::Text(text)) => Some(text),
        _ => Some(""),
    }
}

/// The patterns `node` exposes, derived from its role, states, value and advertised actions.
#[must_use]
pub fn patterns_for(node: &AccessibilityNode) -> PatternSet {
    let role = node.access_role;
    let radio = matches!(role, AccessRole::Radio);
    let toggle = (node.states.checked.is_some() && !radio) || node.states.pressed.is_some();
    let selection_item = radio || node.states.selected.is_some();
    let expand_collapse = node.states.expanded.is_some()
        || node.supports(AccessActionKind::Expand)
        || node.supports(AccessActionKind::Collapse);
    let range_value = matches!(node.value, Some(AccessValue::Number { .. }));
    let text_value = is_text_input(role)
        || (matches!(node.value, Some(AccessValue::Text(_))) && !toggle && !selection_item);
    // A button is there to be pressed, also one that shows where one is, as in a sidebar.
    let invoke = node.supports(AccessActionKind::Press)
        && !toggle
        && (!selection_item || matches!(role, AccessRole::Button))
        && !expand_collapse
        && !range_value
        && !text_value;
    PatternSet {
        invoke,
        toggle,
        range_value,
        value: text_value,
        expand_collapse,
        selection_item,
        scroll_item: node.supports(AccessActionKind::ScrollIntoView),
        text: text_content(node).is_some(),
        table: role == AccessRole::Table,
        table_item: role == AccessRole::Cell,
    }
}

/// Numeric range data for `IRangeValueProvider`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RangeInfo {
    /// Current value.
    pub value: f64,
    /// Minimum.
    pub min: f64,
    /// Maximum.
    pub max: f64,
    /// Amount of one increment.
    pub small_change: f64,
    /// Amount of a page-sized change.
    pub large_change: f64,
    /// Whether the value cannot be changed.
    pub read_only: bool,
}

/// Range data for a node with a numeric value.
#[must_use]
pub fn range_info(node: &AccessibilityNode) -> Option<RangeInfo> {
    let AccessValue::Number {
        now,
        min,
        max,
        step,
        ..
    } = node.value.as_ref()?
    else {
        return None;
    };
    let span = (max - min).abs();
    let small = if *step > 0. && step.is_finite() {
        *step
    } else {
        span / 100.
    };
    let large = (small * 10.).min(span).max(small);
    Some(RangeInfo {
        value: *now,
        min: *min,
        max: *max,
        small_change: small,
        large_change: large,
        read_only: node.states.read_only
            || !(node.supports(AccessActionKind::SetValue)
                || node.supports(AccessActionKind::Increment)),
    })
}

/// Text and read-only flag for `IValueProvider`.
#[must_use]
pub fn value_info(node: &AccessibilityNode) -> (String, bool) {
    let text = node
        .value
        .as_ref()
        .filter(|_| !node.states.protected)
        .map(AccessValue::display)
        .unwrap_or_default();
    let read_only = node.states.read_only || !node.supports(AccessActionKind::SetValue);
    (text, read_only)
}

/// Current `ToggleState` of a node, from `checked` or `pressed`.
#[must_use]
pub fn node_toggle_state(node: &AccessibilityNode) -> i32 {
    toggle_state(
        node.states
            .checked
            .or(node.states.pressed)
            .unwrap_or(Toggled::False),
    )
}

/// Whether a node counts as selected for `ISelectionItemProvider`.
#[must_use]
pub fn node_is_selected(node: &AccessibilityNode) -> bool {
    node.states
        .selected
        .unwrap_or(node.states.checked == Some(Toggled::True))
}

/// Whether the node can receive keyboard focus.
#[must_use]
pub fn is_keyboard_focusable(node: &AccessibilityNode) -> bool {
    node.interactive && !node.states.disabled && node.supports(AccessActionKind::Focus)
}

/// Whether the node belongs in UIA's control view.
#[must_use]
pub fn is_control_element(node: &AccessibilityNode) -> bool {
    !(matches!(node.access_role, AccessRole::Group) && node.label.is_empty() && !node.interactive)
}

/// Stable automation id for a node.
#[must_use]
pub fn automation_id(id: WidgetId) -> String {
    format!("rusty-gui:{:016x}", id.raw())
}

/// Runtime id for a non-root node: `[UiaAppendRuntimeId, high, low]`.
#[must_use]
pub fn runtime_id(id: WidgetId) -> Vec<i32> {
    let raw = id.raw();
    vec![
        UIA_APPEND_RUNTIME_ID,
        (raw >> 32) as u32 as i32,
        raw as u32 as i32,
    ]
}

/// A UIA property value that can be turned into a `VARIANT`.
#[derive(Debug, Clone, PartialEq)]
pub enum PropValue {
    /// `VT_I4`.
    I4(i32),
    /// `VT_R8`.
    R8(f64),
    /// `VT_BOOL`.
    Bool(bool),
    /// `VT_BSTR`.
    Str(String),
}

fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// Value of UIA property `property_id` for `node`; `None` means "not supported" (`VT_EMPTY`).
#[must_use]
pub fn property_value(node: &AccessibilityNode, property_id: i32) -> Option<PropValue> {
    use PropValue as V;
    match property_id {
        property::CONTROL_TYPE => Some(V::I4(control_type(node.access_role))),
        property::LOCALIZED_CONTROL_TYPE => {
            localized_control_type(node.access_role).map(|s| V::Str(s.to_owned()))
        }
        property::NAME => Some(V::Str(node.spoken_name().to_owned())),
        property::HELP_TEXT => node
            .description
            .as_ref()
            .filter(|d| !d.is_empty())
            .map(|d| V::Str(d.clone())),
        property::ACCELERATOR_KEY => node
            .shortcut
            .as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| V::Str(s.clone())),
        property::AUTOMATION_ID => Some(V::Str(automation_id(node.id))),
        property::IS_ENABLED => Some(V::Bool(!node.states.disabled)),
        property::IS_PASSWORD => Some(V::Bool(node.states.protected)),
        property::HAS_KEYBOARD_FOCUS => Some(V::Bool(node.focused)),
        property::IS_KEYBOARD_FOCUSABLE => Some(V::Bool(is_keyboard_focusable(node))),
        property::IS_CONTROL_ELEMENT => Some(V::Bool(is_control_element(node))),
        property::IS_CONTENT_ELEMENT => Some(V::Bool(is_control_element(node))),
        property::IS_OFFSCREEN => Some(V::Bool(false)),
        property::FRAMEWORK_ID => Some(V::Str("RustyGui".to_owned())),
        property::IS_REQUIRED_FOR_FORM => Some(V::Bool(node.states.required)),
        property::LIVE_SETTING => Some(V::I4(match node.live {
            LivePoliteness::Off => 0,
            LivePoliteness::Polite => 1,
            LivePoliteness::Assertive => 2,
        })),
        property::TOGGLE_STATE if patterns_for(node).toggle => Some(V::I4(node_toggle_state(node))),
        property::SELECTION_ITEM_IS_SELECTED if patterns_for(node).selection_item => {
            Some(V::Bool(node_is_selected(node)))
        }
        property::EXPAND_COLLAPSE_STATE if patterns_for(node).expand_collapse => Some(V::I4(
            expand_collapse_state(node.states.expanded.unwrap_or(false)),
        )),
        property::LEVEL => node.level.map(|n| V::I4(count(n))),
        property::POSITION_IN_SET => node.place.map(|(at, _)| V::I4(count(at))),
        property::SIZE_OF_SET => node.place.map(|(_, of)| V::I4(count(of))),
        property::HEADING_LEVEL => match node.access_role {
            // `HeadingLevel1` is 80051, one after "none".
            AccessRole::Heading(level) => Some(V::I4(80050 + i32::from(level.clamp(1, 9)))),
            _ => None,
        },
        property::RANGE_VALUE_VALUE => range_info(node).map(|r| V::R8(r.value)),
        property::VALUE_VALUE if patterns_for(node).value => Some(V::Str(value_info(node).0)),
        _ => None,
    }
}

/// A rectangle in screen coordinates, as `UiaRect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenRect {
    /// Left edge.
    pub left: f64,
    /// Top edge.
    pub top: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// Converts window-content bounds to screen coordinates.
///
/// `origin` is the screen position of the client-area origin (from `ClientToScreen`) and `scale`
/// the physical pixels per logical pixel.
#[must_use]
pub fn bounds_to_screen(bounds: Rect, origin: (i32, i32), scale: f32) -> ScreenRect {
    let scale = f64::from(scale);
    ScreenRect {
        left: f64::from(origin.0) + f64::from(bounds.x) * scale,
        top: f64::from(origin.1) + f64::from(bounds.y) * scale,
        width: f64::from(bounds.width) * scale,
        height: f64::from(bounds.height) * scale,
    }
}

/// Converts a screen position to logical window-content coordinates.
#[must_use]
pub fn screen_to_logical(x: f64, y: f64, origin: (i32, i32), scale: f32) -> Point {
    let scale = f64::from(scale).max(f64::EPSILON);
    Point::new(
        ((x - f64::from(origin.0)) / scale) as f32,
        ((y - f64::from(origin.1)) / scale) as f32,
    )
}

/// `NavigateDirection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigateDirection {
    /// Parent element.
    Parent,
    /// Next sibling.
    NextSibling,
    /// Previous sibling.
    PreviousSibling,
    /// First child.
    FirstChild,
    /// Last child.
    LastChild,
}

impl NavigateDirection {
    /// Decodes the raw `NavigateDirection` enum value.
    #[must_use]
    pub fn from_raw(raw: i32) -> Option<Self> {
        match raw {
            0 => Some(Self::Parent),
            1 => Some(Self::NextSibling),
            2 => Some(Self::PreviousSibling),
            3 => Some(Self::FirstChild),
            4 => Some(Self::LastChild),
            _ => None,
        }
    }
}

fn find_parent(node: &AccessibilityNode, id: WidgetId) -> Option<&AccessibilityNode> {
    if node.children.iter().any(|c| c.id == id) {
        return Some(node);
    }
    node.children.iter().find_map(|c| find_parent(c, id))
}

/// Parent of `id`, `None` for the root or an unknown id.
#[must_use]
pub fn parent_of(tree: &AccessibilityTree, id: WidgetId) -> Option<WidgetId> {
    find_parent(&tree.root, id).map(|p| p.id)
}

/// Neighbor of `id` in `direction`; `None` when there is none (or `id` is unknown).
#[must_use]
pub fn navigate(
    tree: &AccessibilityTree,
    id: WidgetId,
    direction: NavigateDirection,
) -> Option<WidgetId> {
    match direction {
        NavigateDirection::Parent => parent_of(tree, id),
        NavigateDirection::FirstChild => tree.find(id)?.children.first().map(|c| c.id),
        NavigateDirection::LastChild => tree.find(id)?.children.last().map(|c| c.id),
        NavigateDirection::NextSibling | NavigateDirection::PreviousSibling => {
            let parent = find_parent(&tree.root, id)?;
            let index = parent.children.iter().position(|c| c.id == id)?;
            let neighbor = if direction == NavigateDirection::NextSibling {
                parent.children.get(index + 1)
            } else {
                index.checked_sub(1).and_then(|i| parent.children.get(i))
            };
            neighbor.map(|c| c.id)
        }
    }
}

fn deepest_at(node: &AccessibilityNode, p: Point) -> Option<WidgetId> {
    if !node.bounds.contains_half_open(p) {
        return None;
    }
    // Later siblings paint on top, so they win hit tests.
    node.children
        .iter()
        .rev()
        .find_map(|c| deepest_at(c, p))
        .or(Some(node.id))
}

/// Deepest element under logical point `p`.
///
/// A point inside the root's bounds but on no child resolves to the root; a point outside it
/// resolves to nothing.
#[must_use]
pub fn hit_test(tree: &AccessibilityTree, p: Point) -> Option<WidgetId> {
    deepest_at(&tree.root, p)
}

fn require_enabled(node: &AccessibilityNode) -> Result<(), UiaError> {
    if node.states.disabled {
        Err(UiaError::ElementNotEnabled)
    } else {
        Ok(())
    }
}

/// Action performed by `IInvokeProvider::Invoke`.
pub fn invoke_action(node: &AccessibilityNode) -> Result<AccessAction, UiaError> {
    require_enabled(node)?;
    if patterns_for(node).invoke {
        Ok(AccessAction::Press)
    } else {
        Err(UiaError::NotSupported)
    }
}

/// Action performed by `IToggleProvider::Toggle`.
pub fn toggle_action(node: &AccessibilityNode) -> Result<AccessAction, UiaError> {
    require_enabled(node)?;
    if patterns_for(node).toggle && node.supports(AccessActionKind::Press) {
        Ok(AccessAction::Press)
    } else {
        Err(UiaError::NotSupported)
    }
}

/// Action performed by `ISelectionItemProvider::Select`; `None` when already selected.
pub fn select_action(node: &AccessibilityNode) -> Result<Option<AccessAction>, UiaError> {
    require_enabled(node)?;
    if !patterns_for(node).selection_item || !node.supports(AccessActionKind::Press) {
        return Err(UiaError::NotSupported);
    }
    Ok(if node_is_selected(node) {
        None
    } else {
        Some(AccessAction::Press)
    })
}

/// Action performed by `IRangeValueProvider::SetValue`; the value is clamped into the range.
pub fn range_set_action(node: &AccessibilityNode, value: f64) -> Result<AccessAction, UiaError> {
    require_enabled(node)?;
    let info = range_info(node).ok_or(UiaError::NotSupported)?;
    if info.read_only {
        return Err(UiaError::ElementNotEnabled);
    }
    if !value.is_finite() {
        return Err(UiaError::InvalidArg);
    }
    let (lo, hi) = if info.min <= info.max {
        (info.min, info.max)
    } else {
        (info.max, info.min)
    };
    Ok(AccessAction::SetValueNumber(value.clamp(lo, hi)))
}

/// Action performed by `IValueProvider::SetValue`.
pub fn value_set_action(node: &AccessibilityNode, text: &str) -> Result<AccessAction, UiaError> {
    require_enabled(node)?;
    if !patterns_for(node).value {
        return Err(UiaError::NotSupported);
    }
    if value_info(node).1 {
        return Err(UiaError::ElementNotEnabled);
    }
    Ok(AccessAction::SetValueText(text.to_owned()))
}

/// Action performed by `IExpandCollapseProvider::Expand`; `None` when already expanded.
pub fn expand_action(node: &AccessibilityNode) -> Result<Option<AccessAction>, UiaError> {
    require_enabled(node)?;
    if !patterns_for(node).expand_collapse {
        return Err(UiaError::NotSupported);
    }
    Ok(if node.states.expanded == Some(true) {
        None
    } else {
        Some(AccessAction::Expand)
    })
}

/// Action performed by `IExpandCollapseProvider::Collapse`; `None` when already collapsed.
pub fn collapse_action(node: &AccessibilityNode) -> Result<Option<AccessAction>, UiaError> {
    require_enabled(node)?;
    if !patterns_for(node).expand_collapse {
        return Err(UiaError::NotSupported);
    }
    Ok(if node.states.expanded == Some(true) {
        Some(AccessAction::Collapse)
    } else {
        None
    })
}

/// Action performed by `IScrollItemProvider::ScrollIntoView`.
pub fn scroll_into_view_action(node: &AccessibilityNode) -> Result<AccessAction, UiaError> {
    if patterns_for(node).scroll_item {
        Ok(AccessAction::ScrollIntoView)
    } else {
        Err(UiaError::NotSupported)
    }
}

/// Action performed by `IRawElementProviderFragment::SetFocus`.
pub fn focus_action(node: &AccessibilityNode) -> Result<AccessAction, UiaError> {
    if is_keyboard_focusable(node) {
        Ok(AccessAction::Focus)
    } else {
        Err(UiaError::NotSupported)
    }
}

/// `StructureChangeType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructureChange {
    /// A child was added.
    ChildAdded,
    /// A child was removed.
    ChildRemoved,
    /// The children of the element changed in several ways at once.
    ChildrenInvalidated,
}

impl StructureChange {
    /// Raw `StructureChangeType` value.
    #[must_use]
    pub const fn raw(self) -> i32 {
        match self {
            Self::ChildAdded => 0,
            Self::ChildRemoved => 1,
            Self::ChildrenInvalidated => 2,
        }
    }
}

/// `NotificationProcessing` values used for announcements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationProcessing {
    /// Deliver every notification, interrupting speech (`ImportantAll`).
    ImportantAll,
    /// Interrupt with only the newest notification (`ImportantMostRecent`).
    ImportantMostRecent,
    /// Queue every notification (`All`).
    All,
    /// Keep only the newest queued notification (`MostRecent`).
    MostRecent,
}

impl NotificationProcessing {
    /// Raw `NotificationProcessing` value.
    #[must_use]
    pub const fn raw(self) -> i32 {
        match self {
            Self::ImportantAll => 0,
            Self::ImportantMostRecent => 1,
            Self::All => 2,
            Self::MostRecent => 3,
        }
    }
}

/// `NotificationKind::Other`.
pub const NOTIFICATION_KIND_OTHER: i32 = 4;

/// An event to raise through the UIA client API.
#[derive(Debug, Clone, PartialEq)]
pub enum UiaEvent {
    /// `UIA_AutomationFocusChangedEventId` for the newly focused element.
    FocusChanged {
        /// Focused element.
        id: WidgetId,
    },
    /// `UIA_AutomationPropertyChangedEventId`.
    PropertyChanged {
        /// Changed element.
        id: WidgetId,
        /// `UIA_PropertyId`.
        property: i32,
        /// New value.
        value: PropValue,
    },
    /// `UIA_StructureChangedEventId`.
    StructureChanged {
        /// Element whose children changed.
        id: WidgetId,
        /// Kind of change.
        kind: StructureChange,
    },
    /// `UIA_Text_TextChangedEventId`: other words in a text.
    TextChanged {
        /// Element with the text.
        id: WidgetId,
    },
    /// `UIA_Text_TextSelectionChangedEventId`: the caret moved or other words are selected.
    TextSelectionChanged {
        /// Element with the text.
        id: WidgetId,
    },
    /// `UiaRaiseNotificationEvent` for a live-region announcement.
    Notification {
        /// Live region element.
        id: WidgetId,
        /// Text to announce.
        text: String,
        /// Delivery policy.
        processing: NotificationProcessing,
    },
    /// `UIA_LiveRegionChangedEventId`.
    LiveRegionChanged {
        /// Live region element.
        id: WidgetId,
    },
}

fn state_events(old: &AccessibilityNode, new: &AccessibilityNode, out: &mut Vec<UiaEvent>) {
    let id = new.id;
    let patterns = patterns_for(new);
    let mut push = |property, value| {
        out.push(UiaEvent::PropertyChanged {
            id,
            property,
            value,
        });
    };
    if old.states.disabled != new.states.disabled {
        push(property::IS_ENABLED, PropValue::Bool(!new.states.disabled));
    }
    if patterns.toggle && node_toggle_state(old) != node_toggle_state(new) {
        push(
            property::TOGGLE_STATE,
            PropValue::I4(node_toggle_state(new)),
        );
    }
    if patterns.selection_item && node_is_selected(old) != node_is_selected(new) {
        push(
            property::SELECTION_ITEM_IS_SELECTED,
            PropValue::Bool(node_is_selected(new)),
        );
    }
    if patterns.expand_collapse && old.states.expanded != new.states.expanded {
        push(
            property::EXPAND_COLLAPSE_STATE,
            PropValue::I4(expand_collapse_state(new.states.expanded.unwrap_or(false))),
        );
    }
}

/// The UIA events a change from `old` to `new` raises, in a stable order.
///
/// Created and removed elements surface as [`UiaEvent::StructureChanged`] on their parent (via the
/// parent's `Children` change), because UIA cannot raise events for elements that no longer exist.
#[must_use]
pub fn events_for(old: &AccessibilityTree, new: &AccessibilityTree) -> Vec<UiaEvent> {
    let mut out = Vec::new();
    let (by_id_before, by_id_after) = (old.by_id(), new.by_id());
    for change in diff_trees(old, new) {
        match change {
            AccessibilityChange::Created { .. } | AccessibilityChange::Removed { .. } => {}
            AccessibilityChange::Changed { id, changes } => {
                let (Some(&before), Some(&after)) = (by_id_before.get(&id), by_id_after.get(&id))
                else {
                    continue;
                };
                if changes.contains(&NodeChange::Children) {
                    out.push(UiaEvent::StructureChanged {
                        id,
                        kind: StructureChange::ChildrenInvalidated,
                    });
                }
                if changes.contains(&NodeChange::Role) {
                    out.push(UiaEvent::PropertyChanged {
                        id,
                        property: property::CONTROL_TYPE,
                        value: PropValue::I4(control_type(after.access_role)),
                    });
                }
                if changes.contains(&NodeChange::Name) {
                    out.push(UiaEvent::PropertyChanged {
                        id,
                        property: property::NAME,
                        value: PropValue::Str(after.label.clone()),
                    });
                }
                if changes.contains(&NodeChange::Description) {
                    out.push(UiaEvent::PropertyChanged {
                        id,
                        property: property::HELP_TEXT,
                        value: PropValue::Str(after.description.clone().unwrap_or_default()),
                    });
                }
                if changes.contains(&NodeChange::Value) {
                    if let Some(range) = range_info(after) {
                        out.push(UiaEvent::PropertyChanged {
                            id,
                            property: property::RANGE_VALUE_VALUE,
                            value: PropValue::R8(range.value),
                        });
                    } else if patterns_for(after).value {
                        out.push(UiaEvent::PropertyChanged {
                            id,
                            property: property::VALUE_VALUE,
                            value: PropValue::Str(value_info(after).0),
                        });
                    }
                }
                if patterns_for(after).text {
                    if changes.contains(&NodeChange::Value) {
                        out.push(UiaEvent::TextChanged { id });
                    }
                    if changes.contains(&NodeChange::TextSelection) {
                        out.push(UiaEvent::TextSelectionChanged { id });
                    }
                }
                if changes.contains(&NodeChange::States) {
                    state_events(before, after, &mut out);
                }
            }
            AccessibilityChange::FocusMoved { to, .. } => {
                if let Some(id) = to {
                    out.push(UiaEvent::FocusChanged { id });
                }
            }
            AccessibilityChange::Announcement {
                id,
                text,
                politeness,
            } => {
                let node = by_id_after.get(&id);
                let printed = node.is_some_and(|n| n.access_role == AccessRole::Terminal);
                if !printed {
                    out.push(UiaEvent::LiveRegionChanged { id });
                }
                out.push(UiaEvent::Notification {
                    id,
                    text,
                    processing: if printed {
                        // The next lines of a program do not replace those before.
                        NotificationProcessing::All
                    } else if politeness == LivePoliteness::Assertive {
                        NotificationProcessing::ImportantMostRecent
                    } else {
                        NotificationProcessing::MostRecent
                    },
                });
            }
        }
    }
    out
}
