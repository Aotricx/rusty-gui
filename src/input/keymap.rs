//! Context-sensitive keyboard shortcuts (single chord, exact-string context).
//!
//! Superseded by [`super::KeyBindings`] / [`super::KeyDispatcher`], which add context predicates,
//! keystroke sequences, precedence, reverse lookup, and runtime integration. This simple map is
//! kept for compatibility.

use super::ActionId;
use crate::{Key, Modifiers};

/// A logical key with an exact set of modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyChord {
    /// Key to match.
    pub key: Key,
    /// All required modifier flags.
    pub modifiers: Modifiers,
}

#[derive(Debug)]
struct Binding {
    chord: KeyChord,
    context: Option<String>,
    action: ActionId,
}

/// Contextual bindings with global fallbacks.
#[derive(Debug, Default)]
pub struct Keymap {
    bindings: Vec<Binding>,
}

impl Keymap {
    /// Creates an empty keymap.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds or replaces a shortcut in a named context, or globally for `None`.
    pub fn bind(&mut self, chord: KeyChord, context: Option<&str>, action: ActionId) {
        if let Some(binding) = self
            .bindings
            .iter_mut()
            .find(|binding| binding.chord == chord && binding.context.as_deref() == context)
        {
            binding.action = action;
        } else {
            self.bindings.push(Binding {
                chord,
                context: context.map(str::to_owned),
                action,
            });
        }
    }

    /// Resolves an exact context match before a global binding, regardless of insertion order.
    #[must_use]
    pub fn resolve(
        &self,
        key: Key,
        modifiers: Modifiers,
        context: Option<&str>,
    ) -> Option<ActionId> {
        let chord = KeyChord { key, modifiers };
        let mut global = None;
        for binding in self.bindings.iter().filter(|b| b.chord == chord) {
            if binding.context.as_deref() == context {
                return Some(binding.action);
            }
            if binding.context.is_none() {
                global = Some(binding.action);
            }
        }
        global
    }
}
