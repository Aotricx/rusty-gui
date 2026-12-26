//! Roles, states, values, and actions.
use crate::event::Key;
use crate::layout::WidgetRole;

/// Semantic role of an element, modelled on WAI-ARIA roles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessRole {
    /// Generic grouping element with no particular meaning.
    Group,
    /// Non-interactive text.
    StaticText,
    /// Heading with a level from 1 (highest) to 6.
    Heading(u8),
    /// Push button.
    Button,
    /// Two- or three-state checkbox.
    Checkbox,
    /// On/off switch.
    Switch,
    /// Radio button.
    Radio,
    /// A row of radio buttons of which one is chosen. Tab reaches it as a whole.
    RadioGroup,
    /// Slider with a numeric range.
    Slider,
    /// Single-line text input.
    TextBox,
    /// Multi-line text input.
    MultilineTextBox,
    /// Search input.
    SearchBox,
    /// Editable or select-only combo box.
    ComboBox,
    /// List box container.
    ListBox,
    /// Option inside a list box or combo box.
    ListBoxOption,
    /// Plain list.
    List,
    /// Item in a plain list.
    ListItem,
    /// Menu popup.
    Menu,
    /// Horizontal menu bar.
    MenuBar,
    /// Menu entry.
    MenuItem,
    /// Tab strip.
    TabList,
    /// Individual tab.
    Tab,
    /// Content panel controlled by a tab.
    TabPanel,
    /// Modal or modeless dialog.
    Dialog,
    /// Dialog requiring an immediate response.
    AlertDialog,
    /// Hover/focus hint.
    Tooltip,
    /// Data table.
    Table,
    /// Table row.
    Row,
    /// Table data cell.
    Cell,
    /// Table column header.
    ColumnHeader,
    /// Hierarchical tree.
    Tree,
    /// Tree node.
    TreeItem,
    /// Progress or activity indicator.
    ProgressBar,
    /// Hyperlink.
    Link,
    /// Image or illustration.
    Image,
    /// Scrollable region.
    ScrollArea,
    /// Advisory live region.
    Status,
    /// Assertive live region.
    Alert,
    /// Terminal emulator surface.
    Terminal,
    /// Long-form document.
    Document,
    /// Visual separator.
    Separator,
    /// Toolbar.
    Toolbar,
}

impl AccessRole {
    /// Default role for an element that declares no semantics.
    #[must_use]
    pub const fn from_widget_role(role: WidgetRole) -> Self {
        match role {
            WidgetRole::Text => Self::StaticText,
            WidgetRole::Control => Self::Button,
            WidgetRole::Container | WidgetRole::Surface | WidgetRole::Overlay => Self::Group,
        }
    }

    /// Whether the role is purely structural and unsuitable for a focusable element.
    #[must_use]
    pub const fn is_structural(self) -> bool {
        matches!(self, Self::Group | Self::StaticText | Self::Separator)
    }

    /// Whether this role exposes a numeric range.
    #[must_use]
    pub const fn is_range(self) -> bool {
        matches!(self, Self::Slider)
    }
}

/// Tri-state toggle value for checkboxes, switches, radios, and pressed buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Toggled {
    /// Off / unchecked.
    False,
    /// On / checked.
    True,
    /// Partially checked.
    Mixed,
}

impl From<bool> for Toggled {
    fn from(value: bool) -> Self {
        if value { Self::True } else { Self::False }
    }
}

/// Boolean and tri-state element states.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AccessStates {
    /// Element ignores input.
    pub disabled: bool,
    /// Checked state for checkbox-like roles.
    pub checked: Option<Toggled>,
    /// Selected state for options, tabs, rows.
    pub selected: Option<bool>,
    /// Expanded state for disclosure-like roles.
    pub expanded: Option<bool>,
    /// Pressed state for toggle buttons.
    pub pressed: Option<Toggled>,
    /// Value cannot be edited.
    pub read_only: bool,
    /// Input is required.
    pub required: bool,
    /// Input fails validation.
    pub invalid: bool,
    /// Element is hidden from assistive technology.
    pub hidden: bool,
    /// The content is a secret (a password or key): its text is never exported and assistive
    /// technology may only replace it as a whole.
    pub protected: bool,
}

/// Current value of an element.
#[derive(Debug, Clone, PartialEq)]
pub enum AccessValue {
    /// Textual value (text input contents, selected option label).
    Text(String),
    /// Numeric value with its range.
    Number {
        /// Current value.
        now: f64,
        /// Minimum value.
        min: f64,
        /// Maximum value.
        max: f64,
        /// Step used by increment/decrement; `0` when continuous.
        step: f64,
        /// Optional human-readable rendering ("42%").
        text: Option<String>,
    },
}

impl AccessValue {
    /// Convenience constructor for a numeric value.
    #[must_use]
    pub fn number(now: f64, min: f64, max: f64, step: f64) -> Self {
        Self::Number {
            now,
            min,
            max,
            step,
            text: None,
        }
    }

    /// Text suitable for speech or a native string value.
    #[must_use]
    pub fn display(&self) -> String {
        match self {
            Self::Text(t) => t.clone(),
            Self::Number {
                now, text: Some(t), ..
            } if now.is_finite() => t.clone(),
            Self::Number { now, .. } => format!("{now}"),
        }
    }
}

/// Politeness of a live region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LivePoliteness {
    /// Not a live region.
    #[default]
    Off,
    /// Announce when the user is idle.
    Polite,
    /// Announce immediately.
    Assertive,
}

/// Sort order of a table column header (`aria-sort`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessSort {
    /// Column is not the sort key.
    None,
    /// Rows run from low to high.
    Ascending,
    /// Rows run from high to low.
    Descending,
    /// Sorted by some other, custom order.
    Other,
}

/// Kind of action an element supports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessActionKind {
    /// Default action (click / activate).
    Press,
    /// Move keyboard focus here.
    Focus,
    /// Increase a value by one step.
    Increment,
    /// Decrease a value by one step.
    Decrement,
    /// Replace the value.
    SetValue,
    /// Type at the caret, over any selected text.
    SetSelectedText,
    /// Move the caret or select text.
    SetTextSelection,
    /// Expand a disclosure.
    Expand,
    /// Collapse a disclosure.
    Collapse,
    /// Scroll the element into view.
    ScrollIntoView,
    /// Open the context menu.
    ShowMenu,
    /// Leave the page for the one before.
    Back,
}

/// A request from assistive technology.
#[derive(Debug, Clone, PartialEq)]
pub enum AccessAction {
    /// Activate (same as a click or Enter).
    Press,
    /// Move keyboard focus.
    Focus,
    /// Increase by one step (same as ArrowUp).
    Increment,
    /// Decrease by one step (same as ArrowDown).
    Decrement,
    /// Replace the text value.
    SetValueText(String),
    /// Replace the numeric value.
    SetValueNumber(f64),
    /// Insert at the caret, or replace the selected text. The editor treats it as typing.
    SetSelectedText(String),
    /// Select these UTF-8 bytes of the text value; an empty range places the caret.
    SetTextSelection(std::ops::Range<usize>),
    /// Expand a disclosure (same as ArrowRight).
    Expand,
    /// Collapse a disclosure (same as ArrowLeft).
    Collapse,
    /// Scroll into view.
    ScrollIntoView,
    /// Show the context menu.
    ShowMenu,
    /// Leave the page for the one before. A phone sends this for its back gesture too, to the
    /// innermost node that declares [`AccessActionKind::Back`].
    Back(BackPhase),
}

/// Where a gesture that goes back stands. One without a gesture is only [`Self::Done`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BackPhase {
    /// A finger came in from the edge.
    Began,
    /// How far it is, from 0 to 1. The page shows what lies behind it.
    Moved(f32),
    /// The finger went back. The page stays.
    Cancelled,
    /// Leave the page.
    Done,
}

impl AccessAction {
    /// The kind of this action.
    #[must_use]
    pub fn kind(&self) -> AccessActionKind {
        match self {
            Self::Press => AccessActionKind::Press,
            Self::Focus => AccessActionKind::Focus,
            Self::Increment => AccessActionKind::Increment,
            Self::Decrement => AccessActionKind::Decrement,
            Self::SetValueText(_) | Self::SetValueNumber(_) => AccessActionKind::SetValue,
            Self::SetSelectedText(_) => AccessActionKind::SetSelectedText,
            Self::SetTextSelection(_) => AccessActionKind::SetTextSelection,
            Self::Expand => AccessActionKind::Expand,
            Self::Collapse => AccessActionKind::Collapse,
            Self::ScrollIntoView => AccessActionKind::ScrollIntoView,
            Self::ShowMenu => AccessActionKind::ShowMenu,
            Self::Back(_) => AccessActionKind::Back,
        }
    }
}

/// The key a focused widget treats as equivalent to `action`, when one exists.
///
/// Widgets implement the keyboard behavior once; accessibility routing reuses it so assistive
/// technology can never diverge from the keyboard path.
#[must_use]
pub fn keyboard_equivalent(action: &AccessAction) -> Option<Key> {
    match action {
        AccessAction::Press => Some(Key::Enter),
        AccessAction::Increment => Some(Key::ArrowUp),
        AccessAction::Decrement => Some(Key::ArrowDown),
        AccessAction::Expand => Some(Key::ArrowRight),
        AccessAction::Collapse => Some(Key::ArrowLeft),
        _ => None,
    }
}

/// Semantic annotations attached to a [`LayoutNode`](crate::LayoutNode).
///
/// Every field is optional; unset fields fall back to values derived from the layout node.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Semantics {
    /// Explicit role; defaults from the node's [`WidgetRole`].
    pub role: Option<AccessRole>,
    /// Accessible name; defaults to the node label.
    pub name: Option<String>,
    /// Longer description.
    pub description: Option<String>,
    /// Keyboard shortcut text, e.g. `"⌘S"`.
    pub shortcut: Option<String>,
    /// Current value.
    pub value: Option<AccessValue>,
    /// Selected UTF-8 bytes of a text value, empty at the caret. Setting it lets assistive
    /// technology move the selection and type over it. Leave it out for secrets.
    pub text_selection: Option<std::ops::Range<usize>>,
    /// The words of a text value that the spelling checker does not know, those in view.
    pub misspelled: Vec<crate::spelling::Misspelling>,
    /// Element whose text names this one, as a visible label does. It has to be in the tree.
    /// Give the same text as [`Self::name`]; [`LayoutNode::labelled_by`](crate::LayoutNode::labelled_by) does both.
    pub labelled_by: Option<crate::WidgetId>,
    /// States.
    pub states: AccessStates,
    /// Live-region politeness.
    pub live: LivePoliteness,
    /// Placeholder / format hint shown inside an empty input (`"YYYY-MM-DD"`).
    ///
    /// Placeholders are *not* names: assistive technology exposes them as a hint, and the
    /// probe reports [`FindingKind::PlaceholderOnlyName`](crate::FindingKind) when a control's
    /// name is nothing but its placeholder.
    pub placeholder: Option<String>,
    /// Stable, non-localized identifier for automation (`AXIdentifier`).
    pub identifier: Option<String>,
    /// Localized description of a custom role (`AXRoleDescription`), e.g. `"color well"`.
    pub role_description: Option<String>,
    /// Sort state for column headers.
    pub sort: Option<AccessSort>,
    /// How deep an item of a tree is, 1 at the outside.
    pub level: Option<usize>,
    /// Which one of how many an item is, counted from 1. A list that has only the rows in view in
    /// the tree sets it, or a reader counts those.
    pub place: Option<(usize, usize)>,
    /// Supported actions. `None` derives them from the role.
    pub actions: Option<Vec<AccessActionKind>>,
}

impl Semantics {
    /// Starts semantics for `role`.
    #[must_use]
    pub fn new(role: AccessRole) -> Self {
        Self {
            role: Some(role),
            ..Self::default()
        }
    }
    /// Sets the accessible name.
    #[must_use]
    pub fn named(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }
    /// Names the element that labels this one, see [`Self::labelled_by`].
    #[must_use]
    pub fn with_labelled_by(mut self, label: crate::WidgetId) -> Self {
        self.labelled_by = Some(label);
        self
    }
    /// Sets the description. An empty one says nothing and counts as none.
    #[must_use]
    pub fn described(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into()).filter(|text: &String| !text.is_empty());
        self
    }
    /// Sets the keyboard shortcut text.
    #[must_use]
    pub fn with_shortcut(mut self, text: impl Into<String>) -> Self {
        self.shortcut = Some(text.into());
        self
    }
    /// Sets the value.
    #[must_use]
    pub fn with_value(mut self, value: AccessValue) -> Self {
        self.value = Some(value);
        self
    }
    /// Sets a text value.
    #[must_use]
    pub fn with_text_value(self, text: impl Into<String>) -> Self {
        self.with_value(AccessValue::Text(text.into()))
    }
    /// Sets the selected UTF-8 bytes of the text value, see [`Self::text_selection`].
    #[must_use]
    pub fn with_text_selection(mut self, range: std::ops::Range<usize>) -> Self {
        self.text_selection = Some(range);
        self
    }
    /// Sets the misspelled words of the text value, see [`Self::misspelled`].
    #[must_use]
    pub fn with_misspelled(mut self, words: Vec<crate::spelling::Misspelling>) -> Self {
        self.misspelled = words;
        self
    }
    /// Sets a numeric value with range.
    #[must_use]
    pub fn with_range(self, now: f64, min: f64, max: f64, step: f64) -> Self {
        self.with_value(AccessValue::number(now, min, max, step))
    }
    /// Marks the element disabled.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.states.disabled = disabled;
        self
    }
    /// Sets the checked state.
    #[must_use]
    pub fn checked(mut self, checked: impl Into<Toggled>) -> Self {
        self.states.checked = Some(checked.into());
        self
    }
    /// Sets the selected state.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.states.selected = Some(selected);
        self
    }
    /// Sets the expanded state.
    #[must_use]
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.states.expanded = Some(expanded);
        self
    }
    /// Sets the pressed state.
    #[must_use]
    pub fn pressed(mut self, pressed: impl Into<Toggled>) -> Self {
        self.states.pressed = Some(pressed.into());
        self
    }
    /// Marks the value read-only.
    #[must_use]
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.states.read_only = read_only;
        self
    }
    /// Marks the content as a secret, see [`AccessStates::protected`].
    #[must_use]
    pub fn protected(mut self, protected: bool) -> Self {
        self.states.protected = protected;
        self
    }
    /// Marks input required.
    #[must_use]
    pub fn required(mut self, required: bool) -> Self {
        self.states.required = required;
        self
    }
    /// Marks input invalid.
    #[must_use]
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.states.invalid = invalid;
        self
    }
    /// Makes this a live region.
    #[must_use]
    pub fn live(mut self, politeness: LivePoliteness) -> Self {
        self.live = politeness;
        self
    }
    /// Sets the placeholder / format hint (never the name).
    #[must_use]
    pub fn with_placeholder(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        self.placeholder = Some(text).filter(|t| !t.trim().is_empty());
        self
    }
    /// Sets the automation identifier.
    ///
    /// Rows that share the id of their widget are known by it when a list moves under a finger, also
    /// when their names change. Without it they are known by their names.
    #[must_use]
    pub fn with_identifier(mut self, id: impl Into<String>) -> Self {
        self.identifier = Some(id.into());
        self
    }
    /// Sets the custom role description.
    #[must_use]
    pub fn with_role_description(mut self, text: impl Into<String>) -> Self {
        self.role_description = Some(text.into());
        self
    }
    /// Sets the column sort state.
    #[must_use]
    pub fn sorted(mut self, sort: AccessSort) -> Self {
        self.sort = Some(sort);
        self
    }
    /// Sets how deep an item of a tree is, 1 at the outside.
    #[must_use]
    pub fn with_level(mut self, level: usize) -> Self {
        self.level = Some(level);
        self
    }
    /// Says that this is item `place` of `count`, counted from 1.
    #[must_use]
    pub fn with_place(mut self, place: usize, count: usize) -> Self {
        self.place = Some((place, count));
        self
    }
    /// Adds `kind` to the declared actions, deriving the role defaults first when none were
    /// declared. `interactive` selects the derivation, as in [`Semantics::default_actions`].
    #[must_use]
    pub fn adding_action(mut self, kind: AccessActionKind, interactive: bool) -> Self {
        let mut actions = self.actions.take().unwrap_or_else(|| {
            Self::default_actions(self.role.unwrap_or(AccessRole::Group), interactive)
        });
        if !actions.contains(&kind) {
            actions.push(kind);
        }
        self.actions = Some(actions);
        self
    }
    /// Declares the supported actions explicitly.
    #[must_use]
    pub fn with_actions(mut self, actions: &[AccessActionKind]) -> Self {
        self.actions = Some(actions.to_vec());
        self
    }

    /// Actions implied by `role` when none are declared.
    #[must_use]
    pub fn default_actions(role: AccessRole, interactive: bool) -> Vec<AccessActionKind> {
        use AccessActionKind::{
            Collapse, Decrement, Expand, Focus, Increment, Press, SetSelectedText, SetValue,
        };
        if !interactive {
            return Vec::new();
        }
        match role {
            AccessRole::Slider => vec![Focus, Increment, Decrement, SetValue],
            AccessRole::TextBox | AccessRole::MultilineTextBox | AccessRole::SearchBox => {
                vec![Focus, SetValue, SetSelectedText]
            }
            AccessRole::ComboBox => vec![Focus, Press, Expand, Collapse],
            AccessRole::Group | AccessRole::StaticText | AccessRole::Separator => vec![Focus],
            _ => vec![Press, Focus],
        }
    }
}
