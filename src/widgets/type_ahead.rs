//! Typing a name to get to a row of a list.
use crate::{Event, EventResponse, Key};

/// How long the letters typed so far survive without another keystroke.
const PATIENCE_MS: f32 = 1000.;

/// The letters typed so far.
#[derive(Debug, Default)]
pub(super) struct TypeAhead {
    typed: String,
    age_ms: f32,
}
impl TypeAhead {
    pub fn is_active(&self) -> bool {
        !self.typed.is_empty()
    }
    pub fn clear(&mut self) {
        self.typed.clear();
    }
    /// The letter of a keystroke that is no shortcut. A space belongs to a name only after its
    /// first letter, before that it is a command.
    pub fn letter(&self, event: &Event) -> Option<char> {
        match event {
            Event::KeyDown {
                key: Key::Character(ch),
                modifiers,
                ..
            } if !ch.is_control() && !modifiers.ctrl && !modifiers.meta && !modifiers.alt => {
                Some(*ch).filter(|ch| *ch != ' ' || self.is_active())
            }
            _ => None,
        }
    }
    /// Adds a letter and returns the row it leads to. A single (or repeated) letter goes from one
    /// row that starts with it to the next, a longer beginning is searched from the current row.
    pub fn find<'a>(
        &mut self,
        ch: char,
        from: usize,
        count: usize,
        name: impl Fn(usize) -> &'a str,
    ) -> Option<usize> {
        self.typed.extend(ch.to_lowercase());
        self.age_ms = 0.;
        let first = self.typed.chars().next()?;
        let cycle = self.typed.chars().all(|c| c == first);
        let (needle, start) = if cycle {
            (first.to_string(), from + 1)
        } else {
            (self.typed.clone(), from)
        };
        (0..count)
            .map(|k| (start + k) % count)
            .find(|&i| name(i).to_lowercase().starts_with(&needle))
    }
    /// Forgets the letters after a while.
    pub fn tick(&mut self, dt_ms: f32) -> EventResponse {
        if self.is_active() {
            self.age_ms += dt_ms;
            if self.age_ms >= PATIENCE_MS {
                self.clear();
            }
        }
        EventResponse {
            request_tick: self.is_active(),
            ..EventResponse::IGNORED
        }
    }
}
