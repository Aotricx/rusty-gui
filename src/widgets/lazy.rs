//! Memoized lazy subtree wrapper.
use crate::tree::Element;
use std::cell::RefCell;

/// Single-entry cache owned by the application. The key must cover every input
/// captured by the owned, immutable subtree, including message mappings.
pub struct Lazy<K, M: 'static> {
    cache: RefCell<Option<(K, Element<'static, M>)>>,
}
impl<K, M> Default for Lazy<K, M> {
    fn default() -> Self {
        Self {
            cache: RefCell::new(None),
        }
    }
}
impl<K: Eq, M> Lazy<K, M> {
    /// Shares the last description on a key hit, rebuilding on a miss.
    pub fn view(&self, key: K, build: impl FnOnce() -> Element<'static, M>) -> Element<'static, M> {
        if let Some((_, element)) = self.cache.borrow().as_ref().filter(|(old, _)| old == &key) {
            return element.clone();
        }
        let element = build();
        self.cache.replace(Some((key, element.clone())));
        element
    }
}
