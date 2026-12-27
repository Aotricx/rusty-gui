//! Keep input and assistive identities with controls when the host replaces a snapshot.
use super::agent::chat_kit::Targets;
use crate::{AccessAction, prelude::*};
use std::{collections::HashMap, hash::Hash};

pub(super) struct Controls<K> {
    pub id: WidgetId,
    pub targets: Targets,
    pub keys: Vec<K>,
}
impl<K: Eq + Hash> Controls<K> {
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            targets: Targets::default(),
            keys: vec![],
        }
    }

    pub fn replace(&mut self, keys: Vec<K>) {
        let old: HashMap<_, _> = self
            .keys
            .iter()
            .enumerate()
            .map(|(i, key)| (key, i))
            .collect();
        let before: Vec<_> = keys.iter().map(|k| old.get(k).copied()).collect();
        let active = self.targets.active;
        self.targets.reorder(&before);
        // A removed control leaves the keyboard on its successor, or the last remaining one.
        if self.targets.active.is_none() && !keys.is_empty() {
            self.targets.active = active.map(|i| i.min(keys.len() - 1));
        }
        self.keys = keys;
    }
    pub fn place(&mut self, rects: Vec<Rect>) {
        self.targets.set(rects, vec![true; self.keys.len()]);
    }
    pub fn event(&mut self, e: &Event, c: &UiContext<'_>) -> (EventResponse, Option<usize>) {
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if c.focused.is_none() && !self.keys.is_empty() {
                self.targets.focus_edge(!modifiers.shift);
                return (
                    EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    },
                    None,
                );
            }
        }
        if matches!(
            e,
            Event::KeyDown {
                key: Key::Escape,
                ..
            } | Event::LongPress { .. }
                | Event::Scroll { .. }
        ) {
            self.targets.pressed = None;
        }
        self.targets.handle(e, self.id, c, true)
    }
    pub fn access(&mut self, id: WidgetId, a: &AccessAction) -> (EventResponse, Option<usize>) {
        if matches!(a, AccessAction::Press | AccessAction::Focus) {
            if let Some(i) = self.targets.index_of(id) {
                if !self.targets.rects[i].is_empty() {
                    self.targets.active = Some(i);
                    self.targets.pressed = None;
                    return (
                        EventResponse {
                            request_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        },
                        (*a == AccessAction::Press).then_some(i),
                    );
                }
            }
        }
        (EventResponse::IGNORED, None)
    }
}
