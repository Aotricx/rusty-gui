//! Context-aware key bindings with multi-keystroke sequences, precedence, reverse lookup,
//! and action availability along the focus path.
//!
//! Precedence: a binding whose context predicate matches *deeper* in the focus path wins; among
//! equal depth the *later-bound* wins. [`KeyBindings::unbind`] (or [`BindingTarget::Unbound`])
//! disables an inherited binding for the same keystrokes.

use crate::runtime::Instant;
use std::sync::Arc;
use std::time::Duration;

use super::{
    ActionId, ContextPredicate, KeyContext, Keystroke, Os, format_keystrokes, parse_keystrokes_for,
};
use crate::WidgetId;
use crate::error::KeyBindingError;
use crate::runtime::{Clock, SystemClock};

/// What a binding does when it matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindingTarget {
    /// Trigger an action.
    Action(ActionId),
    /// Explicitly disable the same keystrokes bound at lower precedence (`NoAction`).
    Unbound,
}

/// One keystroke sequence bound to a target within an optional context predicate.
#[derive(Debug, Clone)]
pub struct KeyBinding {
    keystrokes: Vec<Keystroke>,
    target: BindingTarget,
    predicate: Option<ContextPredicate>,
}

impl KeyBinding {
    /// Keystroke sequence.
    #[must_use]
    pub fn keystrokes(&self) -> &[Keystroke] {
        &self.keystrokes
    }

    /// Bound target.
    #[must_use]
    pub const fn target(&self) -> BindingTarget {
        self.target
    }

    /// Context predicate; `None` means global.
    #[must_use]
    pub fn predicate(&self) -> Option<&ContextPredicate> {
        self.predicate.as_ref()
    }
}

/// Result of resolving a typed keystroke prefix against the bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resolution {
    /// No binding matches this prefix.
    NoMatch,
    /// A longer binding still matches; wait for more keystrokes.
    Pending,
    /// A complete binding matched.
    Match(ActionId),
}

/// Ordered binding collection. Later `bind` calls take precedence over earlier ones.
#[derive(Debug, Clone)]
pub struct KeyBindings {
    bindings: Vec<KeyBinding>,
    os: Os,
}

impl Default for KeyBindings {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyBindings {
    /// Creates an empty set targeting the current OS.
    #[must_use]
    pub fn new() -> Self {
        Self {
            bindings: Vec::new(),
            os: Os::current(),
        }
    }

    /// Overrides the OS used for `os=...` context defaults and display formatting.
    #[must_use]
    pub fn with_os(mut self, os: Os) -> Self {
        self.os = os;
        self
    }

    /// OS used for context defaults and formatting.
    #[must_use]
    pub const fn os(&self) -> Os {
        self.os
    }

    /// All bindings in bind order.
    #[must_use]
    pub fn bindings(&self) -> &[KeyBinding] {
        &self.bindings
    }

    fn push(
        &mut self,
        keys: &str,
        target: BindingTarget,
        context: Option<&str>,
    ) -> Result<&mut Self, KeyBindingError> {
        let keystrokes = parse_keystrokes_for(keys, self.os)?;
        let predicate = context.map(ContextPredicate::parse).transpose()?;
        self.bindings.push(KeyBinding {
            keystrokes,
            target,
            predicate,
        });
        Ok(self)
    }

    /// Binds `keys` (e.g. `"cmd-k cmd-s"`) to `action` when `context` (a predicate string)
    /// matches the focus path; `None` binds globally.
    ///
    /// # Errors
    /// Fails if `keys` or `context` is malformed; nothing is bound in that case.
    pub fn bind(
        &mut self,
        keys: &str,
        action: ActionId,
        context: Option<&str>,
    ) -> Result<&mut Self, KeyBindingError> {
        self.push(keys, BindingTarget::Action(action), context)
    }

    /// Disables `keys` in `context`, shadowing bindings from shallower or earlier contexts.
    ///
    /// # Errors
    /// Fails if `keys` or `context` is malformed.
    pub fn unbind(
        &mut self,
        keys: &str,
        context: Option<&str>,
    ) -> Result<&mut Self, KeyBindingError> {
        self.push(keys, BindingTarget::Unbound, context)
    }

    /// Appends all bindings of `other` (for user overrides layered over defaults).
    pub fn extend(&mut self, other: &KeyBindings) {
        self.bindings.extend(other.bindings.iter().cloned());
    }

    fn stack(&self, stack: &[KeyContext]) -> Vec<KeyContext> {
        stack.iter().map(|c| c.with_os(self.os)).collect()
    }

    /// `(depth, order)` rank when the binding is active for `stack` (already OS-augmented).
    fn rank(binding: &KeyBinding, order: usize, stack: &[KeyContext]) -> Option<(usize, usize)> {
        match &binding.predicate {
            None => Some((0, order)),
            Some(p) => p.depth_of(stack).map(|d| (d, order)),
        }
    }

    /// Best binding per distinct keystroke sequence that extends `typed`, with `Unbound` removed.
    fn effective(
        &self,
        typed: &[Keystroke],
        stack: &[KeyContext],
    ) -> Vec<((usize, usize), &KeyBinding)> {
        let mut best: Vec<((usize, usize), &KeyBinding)> = Vec::new();
        for (order, b) in self.bindings.iter().enumerate() {
            if b.keystrokes.len() < typed.len() || b.keystrokes[..typed.len()] != *typed {
                continue;
            }
            let Some(rank) = Self::rank(b, order, stack) else {
                continue;
            };
            match best.iter_mut().find(|(_, o)| o.keystrokes == b.keystrokes) {
                Some(slot) => {
                    if rank > slot.0 {
                        *slot = (rank, b);
                    }
                }
                None => best.push((rank, b)),
            }
        }
        best.retain(|(_, b)| b.target != BindingTarget::Unbound);
        best
    }

    /// Resolves a typed keystroke prefix against the focus-path context `stack` (root first).
    #[must_use]
    pub fn resolve(&self, typed: &[Keystroke], stack: &[KeyContext]) -> Resolution {
        if typed.is_empty() {
            return Resolution::NoMatch;
        }
        let stack = self.stack(stack);
        let candidates = self.effective(typed, &stack);
        let full = candidates
            .iter()
            .filter(|(_, b)| b.keystrokes.len() == typed.len())
            .max_by_key(|(rank, _)| *rank);
        let pending = candidates
            .iter()
            .filter(|(_, b)| b.keystrokes.len() > typed.len())
            .max_by_key(|(rank, _)| *rank);
        match (full, pending) {
            (Some((fr, b)), Some((pr, _))) if pr <= fr => action_of(b),
            (_, Some(_)) => Resolution::Pending,
            (Some((_, b)), None) => action_of(b),
            (None, None) => Resolution::NoMatch,
        }
    }

    /// Every active, non-shadowed keystroke sequence for `action`, best first.
    #[must_use]
    pub fn bindings_for_action(
        &self,
        action: ActionId,
        stack: &[KeyContext],
    ) -> Vec<Vec<Keystroke>> {
        let augmented = self.stack(stack);
        let mut found: Vec<((usize, usize), Vec<Keystroke>)> = Vec::new();
        for (order, b) in self.bindings.iter().enumerate() {
            if b.target != BindingTarget::Action(action) {
                continue;
            }
            let Some(rank) = Self::rank(b, order, &augmented) else {
                continue;
            };
            if self.resolve(&b.keystrokes, stack) != Resolution::Match(action)
                || found.iter().any(|(_, k)| *k == b.keystrokes)
            {
                continue;
            }
            found.push((rank, b.keystrokes.clone()));
        }
        found.sort_by_key(|a| std::cmp::Reverse(a.0));
        found.into_iter().map(|(_, k)| k).collect()
    }

    /// Best keystroke sequence for `action` in `stack`.
    #[must_use]
    pub fn binding_for_action(
        &self,
        action: ActionId,
        stack: &[KeyContext],
    ) -> Option<Vec<Keystroke>> {
        self.bindings_for_action(action, stack).into_iter().next()
    }

    /// Display label for the best binding, e.g. `⌘K ⌘S` or `Ctrl+K Ctrl+S`.
    #[must_use]
    pub fn shortcut_label(&self, action: ActionId, stack: &[KeyContext]) -> Option<String> {
        self.binding_for_action(action, stack)
            .map(|k| format_keystrokes(&k, self.os))
    }
}

fn action_of(binding: &KeyBinding) -> Resolution {
    match binding.target {
        BindingTarget::Action(a) => Resolution::Match(a),
        BindingTarget::Unbound => Resolution::NoMatch,
    }
}

/// What the dispatcher decided for the keystroke just fed to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DispatchOutcome {
    /// A binding completed; trigger this action.
    Matched(ActionId),
    /// A prefix matched; the keystroke was swallowed while waiting for more.
    Pending,
    /// No binding; deliver the keystrokes in [`DispatchResult::replay`] as ordinary key input.
    Unhandled,
}

/// Dispatcher result. `replay` keystrokes must be delivered (in order) as ordinary key events
/// *before* acting on `outcome`; they are abandoned prefixes, and for
/// [`DispatchOutcome::Unhandled`] they end with the current keystroke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DispatchResult {
    /// Keystrokes to replay as plain key events.
    pub replay: Vec<Keystroke>,
    /// Decision for the current keystroke.
    pub outcome: DispatchOutcome,
}

/// Stateful sequence matcher holding pending keystrokes and a clock-driven timeout.
pub struct KeyDispatcher {
    bindings: KeyBindings,
    clock: Arc<dyn Clock>,
    timeout: Duration,
    pending: Vec<Keystroke>,
    since: Option<Instant>,
}

impl KeyDispatcher {
    /// Default time a partial sequence waits for its next keystroke.
    pub const DEFAULT_TIMEOUT: Duration = Duration::from_millis(1000);

    /// Creates a dispatcher driven by the real clock.
    #[must_use]
    pub fn new(bindings: KeyBindings) -> Self {
        Self::with_clock(bindings, Arc::new(SystemClock::new()))
    }

    /// Creates a dispatcher driven by `clock` (use a `FakeClock` in tests).
    #[must_use]
    pub fn with_clock(bindings: KeyBindings, clock: Arc<dyn Clock>) -> Self {
        Self {
            bindings,
            clock,
            timeout: Self::DEFAULT_TIMEOUT,
            pending: Vec::new(),
            since: None,
        }
    }

    /// Sets the sequence timeout.
    #[must_use]
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Bindings in use.
    #[must_use]
    pub fn bindings(&self) -> &KeyBindings {
        &self.bindings
    }

    /// Mutable access to the bindings; pending input is abandoned.
    pub fn bindings_mut(&mut self) -> &mut KeyBindings {
        self.pending.clear();
        self.since = None;
        &mut self.bindings
    }

    /// Keystrokes waiting for the rest of a sequence.
    #[must_use]
    pub fn pending(&self) -> &[Keystroke] {
        &self.pending
    }

    /// Instant at which pending input expires.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.since.map(|t| t + self.timeout)
    }

    /// Drops pending keystrokes without replaying them.
    pub fn cancel(&mut self) {
        self.pending.clear();
        self.since = None;
    }

    /// Flushes pending keystrokes if the timeout elapsed; the caller replays the returned keys.
    pub fn poll(&mut self) -> Vec<Keystroke> {
        match self.deadline() {
            Some(deadline) if self.clock.now() >= deadline => {
                self.since = None;
                std::mem::take(&mut self.pending)
            }
            _ => Vec::new(),
        }
    }

    /// Feeds one keystroke with the focus-path context `stack` (root first).
    pub fn dispatch(&mut self, keystroke: Keystroke, stack: &[KeyContext]) -> DispatchResult {
        let mut replay = self.poll();
        let mut typed = self.pending.clone();
        typed.push(keystroke);
        let mut resolution = self.bindings.resolve(&typed, stack);
        if resolution == Resolution::NoMatch && !self.pending.is_empty() {
            replay.append(&mut self.pending);
            self.since = None;
            typed = vec![keystroke];
            resolution = self.bindings.resolve(&typed, stack);
        }
        let outcome = match resolution {
            Resolution::Match(action) => {
                self.cancel();
                DispatchOutcome::Matched(action)
            }
            Resolution::Pending => {
                self.pending = typed;
                self.since = Some(self.clock.now());
                DispatchOutcome::Pending
            }
            Resolution::NoMatch => {
                self.cancel();
                replay.push(keystroke);
                DispatchOutcome::Unhandled
            }
        };
        DispatchResult { replay, outcome }
    }
}

/// One node of the focus path: a context and the actions it handles.
#[derive(Debug, Clone, Default)]
pub struct FocusNode {
    /// Widget identity of the node, when it has one.
    pub id: Option<WidgetId>,
    /// Key context contributed by the node.
    pub context: KeyContext,
    /// Actions this node declares handlers for.
    pub actions: Vec<ActionId>,
}

/// Focus path from the root to the focused node, used for context stacks and availability.
#[derive(Debug, Clone, Default)]
pub struct FocusPath {
    nodes: Vec<FocusNode>,
}

impl FocusPath {
    /// Creates an empty path.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a deeper node.
    #[must_use]
    pub fn with(mut self, node: FocusNode) -> Self {
        self.nodes.push(node);
        self
    }

    /// Appends a deeper node in place.
    pub fn push(&mut self, node: FocusNode) {
        self.nodes.push(node);
    }

    /// Nodes root first.
    #[must_use]
    pub fn nodes(&self) -> &[FocusNode] {
        &self.nodes
    }

    /// Context stack root first, as consumed by [`KeyBindings::resolve`].
    #[must_use]
    pub fn contexts(&self) -> Vec<KeyContext> {
        self.nodes.iter().map(|n| n.context.clone()).collect()
    }

    /// Whether any node on the path handles `action`.
    #[must_use]
    pub fn is_action_available(&self, action: ActionId) -> bool {
        self.nodes.iter().any(|n| n.actions.contains(&action))
    }

    /// Every handled action, leaf-first, without duplicates (for menus and command palettes).
    #[must_use]
    pub fn available_actions(&self) -> Vec<ActionId> {
        let mut out = Vec::new();
        for node in self.nodes.iter().rev() {
            for &a in &node.actions {
                if !out.contains(&a) {
                    out.push(a);
                }
            }
        }
        out
    }

    /// Widget ids of nodes handling `action`, leaf-first.
    #[must_use]
    pub fn handlers_for(&self, action: ActionId) -> Vec<WidgetId> {
        self.nodes
            .iter()
            .rev()
            .filter(|n| n.actions.contains(&action))
            .filter_map(|n| n.id)
            .collect()
    }
}
