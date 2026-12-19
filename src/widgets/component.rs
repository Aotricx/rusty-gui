//! Local-state component wrapper bridging local widget messages to parent messages.
//!
//! `Component` is the standard place for state that belongs to one piece of UI and that the
//! rest of the application does not need to know about: an expanded/collapsed flag, a draft
//! string, a selected tab, a hover-driven preview. See "Component vs app state vs Lazy" in
//! `docs/AI-GUIDE.md`.
use crate::tree::Element;
use std::cell::{Cell, RefCell};

/// Application-owned state with an isolated message loop for a child element.
///
/// The child emits *local* messages `L`. The `update` closure passed to
/// [`Component::view`] applies each one to the local state `S` and returns `Some(parent)` to
/// notify the application or `None` to keep it local. A local-only update marks the child's
/// subtree dirty, so it is repainted even though the application model did not change, and
/// bumps [`Component::revision`].
///
/// ```
/// use rusty_gui::{tree::Element, widgets::Component};
///
/// enum Local { Toggle }
/// enum Parent { Saved(bool) }
///
/// // State lives next to the model, not inside the disposable view.
/// let expanded = Component::new(false);
/// # fn child() -> Element<'static, Local> { unimplemented!() }
/// # let _view = || {
/// // In `Application::view`: build the child, then bridge its messages.
/// let element: Element<'_, Parent> = expanded.view(child(), |open, msg| match msg {
///     Local::Toggle => {
///         *open = !*open;
///         None // purely local: the application never sees it
///     }
/// });
/// # element };
/// // The child description reads the state while the view is built.
/// assert!(!expanded.read(|open| *open));
/// ```
///
/// # Using with `Lazy`
///
/// Wrap the component *around* a [`Lazy`](super::Lazy) (`component.view(lazy.view(..), ..)`):
/// local updates dirty the cached subtree, which then repaints. When the cached description
/// itself displays the local state, include [`Component::revision`] in the `Lazy` key.
pub struct Component<S> {
    state: RefCell<S>,
    revision: Cell<u64>,
}
impl<S> Component<S> {
    /// Initializes local state once, independent of disposable view lifetimes.
    pub fn new(state: S) -> Self {
        Self {
            state: RefCell::new(state),
            revision: Cell::new(0),
        }
    }
    /// Reads the current state when constructing a new view.
    pub fn read<R>(&self, read: impl FnOnce(&S) -> R) -> R {
        read(&self.state.borrow())
    }
    /// Counter incremented every time a child message is applied to the local state. Put it in
    /// the key of a [`Lazy`](super::Lazy) whose description depends on this state.
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision.get()
    }
    /// Processes each child message locally. Return `Some` to notify the parent.
    pub fn view<'a, L: 'a, M: 'a>(
        &'a self,
        child: Element<'a, L>,
        update: impl Fn(&mut S, L) -> Option<M> + 'a,
    ) -> Element<'a, M> {
        child.filter_map(move |msg| {
            self.revision.set(self.revision.get().wrapping_add(1));
            update(&mut self.state.borrow_mut(), msg)
        })
    }
}
