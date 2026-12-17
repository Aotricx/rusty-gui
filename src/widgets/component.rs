//! Local-state component wrapper bridging local widget messages to parent messages.
use crate::tree::Element;
use std::cell::RefCell;

/// Application-owned state with an isolated message loop for a child element.
pub struct Component<S>(RefCell<S>);
impl<S> Component<S> {
    /// Initializes local state once, independent of disposable view lifetimes.
    pub fn new(state: S) -> Self {
        Self(RefCell::new(state))
    }
    /// Reads the current state when constructing a new view.
    pub fn read<R>(&self, read: impl FnOnce(&S) -> R) -> R {
        read(&self.0.borrow())
    }
    /// Processes each child message locally. Return `Some` to notify the parent.
    pub fn view<'a, L: 'a, M: 'a>(
        &'a self,
        child: Element<'a, L>,
        update: impl Fn(&mut S, L) -> Option<M> + 'a,
    ) -> Element<'a, M> {
        child.filter_map(move |msg| update(&mut self.0.borrow_mut(), msg))
    }
}
