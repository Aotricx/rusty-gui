//! Accessibility semantics: an in-house, AccessKit-style model that every platform adapter consumes.
//!
//! Widgets describe *what they are* by attaching [`Semantics`] to the [`LayoutNode`](crate::LayoutNode)
//! they already return from `layout()`. The runtime snapshots the layout into an
//! [`AccessibilityTree`], diffs consecutive snapshots into [`AccessibilityChange`]s, and routes
//! assistive-technology requests ([`AccessAction`]) back into widgets through
//! [`Widget::handle_accessibility_action`](crate::Widget::handle_accessibility_action), where they
//! behave exactly like the equivalent keyboard or pointer input.
//!
//! # Model
//!
//! * [`AccessRole`] — what the element is (button, slider, tab, table row, …). Untouched widgets
//!   fall back to a role derived from their [`WidgetRole`](crate::WidgetRole).
//! * [`AccessStates`] — disabled, checked (tri-state), selected, expanded, pressed, read-only,
//!   required, invalid.
//! * [`AccessValue`] — text or numeric (`min`/`max`/`now`/`step`) value.
//! * [`LivePoliteness`] — live-region announcements.
//! * [`AccessActionKind`] — the actions an element advertises.
//!
//! # Name quality
//!
//! A name must say what the control is *for*. Widget type names (`"Slider"`, `"Panel"`) and
//! placeholders / format hints (`"YYYY-MM-DD"`) are not names: give widgets `with_label(..)`,
//! keep the hint in [`Semantics::placeholder`], and let titled panels declare a [`AccessRole::Group`]
//! named after their heading. [`name_issue`] powers the probe findings
//! `GenericAccessibleName` and `PlaceholderOnlyName`. Layout-only wrappers (non-interactive
//! containers without semantics) are omitted from the tree; see [`is_layout_only`].
//!
//! # Porting to other platforms (design notes, not implemented)
//!
//! **Windows UI Automation.** Implement one `IRawElementProviderSimple` /
//! `IRawElementProviderFragment` per [`AccessibilityNode`], keyed by `WidgetId`. `AccessRole`
//! maps to `UIA_ControlTypeId` (Button, CheckBox, Slider, Tab/TabItem, DataItem, …); `value`
//! feeds `IValueProvider` / `IRangeValueProvider`; `states.checked` feeds `IToggleProvider`;
//! `expanded` feeds `IExpandCollapseProvider`; `actions` select which patterns are exposed
//! (`Press` → `IInvokeProvider::Invoke`, `ScrollIntoView` → `IScrollItemProvider`).
//! [`AccessibilityChange`] maps to `UiaRaiseAutomationEvent` / `UiaRaiseAutomationPropertyChangedEvent`
//! and `UIA_LiveRegionChangedEventId` for live announcements.
//!
//! **Linux AT-SPI.** Export each node on the accessibility bus as an `org.a11y.atspi.Accessible`
//! object whose path embeds the `WidgetId`; roles map to `ATSPI_ROLE_*`, states to the
//! `StateSet` bitfield, `value` to the `Value` / `Text` interfaces, and `actions` to the `Action`
//! interface. Changes map to `ChildrenChanged`, `PropertyChange`, `StateChanged`,
//! `Focus` and `Announcement` signals.
//!
//! Both adapters call [`AccessibilityTree::from_layout`] after each layout pass, diff with
//! [`diff_trees`] to emit incremental notifications, and forward OS requests through the same
//! `perform_accessibility_action(id, AccessAction)` host entry point used by macOS.

mod diff;
mod model;
mod quality;
mod tree;

pub use diff::{AccessibilityChange, NodeChange, diff_trees};
pub use model::{
    AccessAction, AccessActionKind, AccessRole, AccessSort, AccessStates, AccessValue,
    LivePoliteness, Semantics, Toggled, keyboard_equivalent,
};
pub use quality::{NameIssue, looks_like_format_hint, name_issue};
pub use tree::{AccessibilityNode, AccessibilityTree, Role, is_layout_only};
