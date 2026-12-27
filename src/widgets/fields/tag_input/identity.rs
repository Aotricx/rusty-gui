//! Directory-backed chips use the same draft, layout and editing as plain tags.
use super::TagInput;
use crate::{Avatar, AvatarSize, untrusted::display_text};
use std::collections::{HashMap, HashSet};

/// A resolved identity. The stable key, visible label and submitted address are independent.
#[derive(Debug)]
pub struct IdentityToken {
    id: String,
    pub(super) label: String,
    value: String,
    pub(super) ambiguous: bool,
    pub(super) avatar: Option<Avatar>,
}
impl IdentityToken {
    /// Creates a choice supplied by the host's directory or address resolver.
    pub fn new(id: impl Into<String>, label: impl AsRef<str>, value: impl AsRef<str>) -> Self {
        Self {
            id: id.into(),
            label: display_text(label.as_ref().trim()).into_owned(),
            value: value.as_ref().trim().into(),
            avatar: None,
            ambiguous: false,
        }
    }
    /// Shows a small face inside the chip, with no extra interaction target.
    #[must_use]
    pub fn with_avatar(mut self, avatar: Avatar) -> Self {
        self.avatar = Some(avatar.with_size(AvatarSize::Sm));
        self
    }
    /// Stable directory key.
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Full directory name. Chips show the address when two names match.
    pub fn label(&self) -> &str {
        &self.label
    }
    /// Submitted value, usually an address.
    pub fn value(&self) -> &str {
        &self.value
    }
}

impl TagInput {
    /// Adds already resolved entries and enables chip editing. Plain tags keep their original text.
    #[must_use]
    pub fn with_identities(mut self, entries: impl IntoIterator<Item = IdentityToken>) -> Self {
        self.editable = true;
        let mut ids: HashSet<_> = self
            .tags
            .iter()
            .filter_map(|t| t.identity.as_ref().map(|e| e.id.clone()))
            .collect();
        for entry in entries {
            let id = entry.id.clone();
            if !ids.contains(&id) && self.insert_identity(entry) {
                ids.insert(id);
            }
        }
        self.disambiguate();
        self
    }
    pub(super) fn disambiguate(&mut self) {
        let mut counts = HashMap::new();
        for person in self.tags.iter().filter_map(|t| t.identity.as_ref()) {
            *counts.entry(person.label.clone()).or_insert(0usize) += 1;
        }
        for person in self.tags.iter_mut().filter_map(|t| t.identity.as_mut()) {
            person.ambiguous = counts.get(&person.label).is_some_and(|n| *n > 1);
        }
    }
    fn index_of(&self, id: &str) -> Option<usize> {
        self.tags
            .iter()
            .position(|tag| tag.identity.as_ref().is_some_and(|entry| entry.id == id))
    }
    fn insert_identity(&mut self, entry: IdentityToken) -> bool {
        if !self.add(&entry.value) {
            return false;
        }
        if let Some(tag) = self.tags.last_mut() {
            tag.identity = Some(Box::new(entry));
        }
        true
    }
    /// Replaces the draft with a directory choice. A duplicate id or submitted value
    /// leaves both the draft and the existing choice alone.
    pub fn accept(&mut self, entry: IdentityToken) -> bool {
        if self.disabled || self.index_of(&entry.id).is_some() || !self.insert_identity(entry) {
            return false;
        }
        self.disambiguate();
        self.editable = true;
        self.set_draft("");
        self.changed = true;
        true
    }
    /// Identity for a chip, or none when its text has not been resolved.
    pub fn identity(&self, index: usize) -> Option<&IdentityToken> {
        self.tags.get(index)?.identity.as_deref()
    }
    /// Committed raw entries still awaiting a choice, in display order.
    pub fn unresolved(&self) -> impl Iterator<Item = &str> {
        self.tags
            .iter()
            .filter(|tag| tag.identity.is_none())
            .map(|tag| tag.text.as_str())
    }
    /// Resolves one raw entry in place. Refuses to replace a confirmed choice.
    pub fn resolve(&mut self, index: usize, entry: IdentityToken) -> bool {
        if self.disabled
            || entry.value.is_empty()
            || self.identity(index).is_some()
            || self.index_of(&entry.id).is_some()
            || self.find(&entry.value).is_some_and(|i| i != index)
        {
            return false;
        }
        let Some(tag) = self.tags.get_mut(index) else {
            return false;
        };
        self.positions.remove(&tag.text.to_lowercase());
        self.positions.insert(entry.value.to_lowercase(), index);
        tag.text.clone_from(&entry.value);
        tag.problem = self
            .check
            .as_ref()
            .and_then(|check| (check.0)(&tag.text).err());
        tag.identity = Some(Box::new(entry));
        self.disambiguate();
        self.editable = true;
        self.changed = true;
        true
    }
    /// Refreshes the selected names and faces from a complete directory. A missing
    /// identity or changed address leaves the original value unresolved for review.
    pub fn reconcile(&mut self, directory: impl IntoIterator<Item = IdentityToken>) {
        let mut pending: HashMap<_, _> = self
            .tags
            .iter_mut()
            .enumerate()
            .filter_map(|(i, tag)| tag.identity.take().map(|entry| (entry.id, i)))
            .collect();
        for entry in directory {
            if pending.is_empty() {
                break;
            }
            if let Some(i) = pending.remove(&entry.id) {
                let tag = &mut self.tags[i];
                if entry.value == tag.text {
                    tag.identity = Some(Box::new(entry));
                } else {
                    self.changed = true;
                }
            }
        }
        self.changed |= !pending.is_empty();
        self.disambiguate();
    }
    /// Reopens a chosen address by its stable key.
    pub fn edit_id(&mut self, id: &str) -> bool {
        self.index_of(id).is_some_and(|i| self.edit(i))
    }
    /// The key of the most recent identity returned to the draft, if any.
    pub fn take_edited_id(&mut self) -> Option<String> {
        self.edited_id.take()
    }
    /// Removes a chosen identity and leaves any draft alone.
    pub fn remove_id(&mut self, id: &str) -> Option<String> {
        let index = self.index_of(id)?;
        self.changed = true;
        self.remove(index)
    }
}
