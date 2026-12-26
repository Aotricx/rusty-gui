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
//! # Platform adapters
//!
//! **Windows UI Automation (implemented).** The platform-independent mapping lives in [`uia`]
//! and is unit-tested on every OS: `AccessRole` → `UIA_ControlTypeId`, node → control patterns
//! ([`uia::patterns_for`]), node → property values ([`uia::property_value`]), tree navigation and
//! hit testing, pattern calls → [`AccessAction`]s (`Invoke`/`Toggle`/`Select` → `Press`,
//! `RangeValue::SetValue` → `SetValueNumber`, `Value::SetValue` → `SetValueText`,
//! `Expand`/`Collapse`, `ScrollIntoView`, `SetFocus`), and [`diff_trees`] output → UIA events
//! ([`uia::events_for`]: focus, property changes, structure changes, live-region notifications).
//! `platform::windows_accessibility` (Windows only) wraps that in hand-written COM objects:
//! `IRawElementProviderSimple`, `IRawElementProviderFragment`, `IRawElementProviderFragmentRoot`
//! and the Invoke, Toggle, RangeValue, Value, ExpandCollapse, SelectionItem and ScrollItem
//! patterns share one reference-counted object per element that stores only the window handle
//! and the stable `WidgetId`. Every call re-resolves the node in the latest snapshot and fails
//! with `UIA_E_ELEMENTNOTAVAILABLE` when it is gone. Providers declare
//! `ServerSideProvider | UseComThreading` and the window thread joins an STA, so calls arrive on
//! the window thread; pattern methods only queue actions and post a window message, so they
//! never re-enter the widget tree. `WM_GETOBJECT(UiaRootObjectId)` returns the root through
//! `UiaReturnRawElementProvider`; events are raised after each layout only while a UIA client is
//! listening; teardown calls `UiaDisconnectAllProviders`.
//!
//! **Linux AT-SPI** (implemented in `platform::atspi`, over the in-house `platform::dbus`
//! client; opt out with `RUSTY_GUI_A11Y=0`). Exports each node on the accessibility bus as an `org.a11y.atspi.Accessible`
//! object whose path embeds the `WidgetId`; roles map to `ATSPI_ROLE_*`, states to the
//! `StateSet` bitfield, `value` to the `Value` / `Text` interfaces, and `actions` to the `Action`
//! interface. Changes map to `ChildrenChanged`, `PropertyChange`, `StateChanged`,
//! `Focus` and `Announcement` signals.
//!
//! The Linux adapter and the Windows adapter both call [`AccessibilityTree::from_layout`] after each layout pass, diff with
//! [`diff_trees`] to emit incremental notifications, and forward OS requests through the same
//! `perform_accessibility_action(id, AccessAction)` host entry point used by macOS.

mod diff;
mod model;
mod quality;
pub(crate) mod reach;
// Only the accessibility code for macOS and Linux asks for it.
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod shape;
pub(crate) mod text_edit;
mod tree;
pub mod uia;
#[cfg(any(windows, test))]
pub(crate) mod uia_text;
#[cfg(any(unix, windows, test))]
#[cfg_attr(not(unix), allow(dead_code))]
pub(crate) mod words;

pub(crate) use diff::announcement_text;
pub use diff::{AccessibilityChange, NodeChange, diff_trees};
pub use model::{
    AccessAction, AccessActionKind, AccessRole, AccessSort, AccessStates, AccessValue, BackPhase,
    LivePoliteness, Semantics, Toggled, keyboard_equivalent,
};
pub use quality::{NameIssue, looks_like_format_hint, name_issue};
pub(crate) use shape::terminal_news;
pub use tree::{AccessibilityNode, AccessibilityTree, Role, is_layout_only};
