//! Declarative [`Element`] wrappers and persistent widget state [`Tree`] reconciliation.
//!
//! This module separates disposable view descriptions (`Element<'a, M>`, which may borrow
//! directly from application state for lifetime `'a`) from long-lived widget interaction state
//! (`Tree`, which retains stable [`WidgetId`](crate::widget::WidgetId)s, caret/scroll state,
//! and invalidation flags across rebuilds).

pub mod element;
pub mod reconcile;
pub mod reuse;
pub mod state;
pub mod widget;

pub use element::Element;
pub use reconcile::{ReconcileReport, reconcile_children};
pub use reuse::ReuseStats;
pub use state::Tree;
pub use widget::{DeclarativeWidget, EventStatus, MessageSink, WidgetOperation};
