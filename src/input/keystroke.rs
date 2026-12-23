//! Keystroke parsing and display formatting.
//!
//! # String format
//! A keystroke is zero or more modifiers followed by one key, joined with `-`:
//! `cmd-s`, `ctrl-shift-p`, `alt-enter`, `cmd--` (the minus key). A *sequence* is several
//! keystrokes separated by whitespace: `cmd-k cmd-s`.
//!
//! Modifiers (case-insensitive): `ctrl`/`control`, `alt`/`option`/`opt`, `shift`,
//! `cmd`/`command`/`super`/`win`/`meta`, and `secondary` — an OS-relative alias resolving to
//! `cmd` on macOS and `ctrl` elsewhere (so `secondary-s` is the platform "Save" chord). Keys: a single character (`a`, `1`, `/`), or a name:
//! `enter`/`return`, `escape`/`esc`, `tab`, `space`, `backspace`, `delete`/`del`, `home`, `end`,
//! `pageup`, `pagedown`, `up`, `down`, `left`, `right`, `insert`/`ins`, `menu`, `f1` to `f24`.

use super::Os;
use crate::error::KeyBindingError;
use crate::{Key, Modifiers};

/// One key press with its modifiers, as matched by key bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Keystroke {
    /// Logical key (characters are lowercase).
    pub key: Key,
    /// Exact modifier set.
    pub modifiers: Modifiers,
}

impl Keystroke {
    /// Builds a keystroke, normalizing characters to lowercase.
    #[must_use]
    pub fn new(key: Key, modifiers: Modifiers) -> Self {
        let key = match key {
            Key::Character(c) => Key::Character(c.to_lowercase().next().unwrap_or(c)),
            other => other,
        };
        Self { key, modifiers }
    }

    /// Converts a key event; `None` for [`Key::Unknown`].
    #[must_use]
    pub fn from_event(key: Key, modifiers: Modifiers) -> Option<Self> {
        (key != Key::Unknown).then(|| Self::new(key, modifiers))
    }

    /// Parses a single keystroke such as `cmd-shift-p`.
    ///
    /// # Errors
    /// Returns [`KeyBindingError::InvalidKeystroke`] for unknown modifiers/keys or duplicates.
    pub fn parse(input: &str) -> Result<Self, KeyBindingError> {
        Self::parse_for(input, Os::current())
    }

    /// Parses a keystroke resolving the `secondary` modifier alias for `os` (`cmd` on macOS,
    /// `ctrl` elsewhere).
    ///
    /// # Errors
    /// Returns [`KeyBindingError::InvalidKeystroke`] for unknown modifiers/keys or duplicates
    /// (including `secondary-ctrl` on a non-macOS target, which names `ctrl` twice).
    pub fn parse_for(input: &str, os: Os) -> Result<Self, KeyBindingError> {
        let fail = |reason: &str| KeyBindingError::InvalidKeystroke {
            input: input.to_owned(),
            reason: reason.to_owned(),
        };
        let mut modifiers = Modifiers::default();
        let mut rest = input;
        while let Some(i) = rest.find('-') {
            if i == 0 || i + 1 >= rest.len() {
                break;
            }
            let slot = match rest[..i].to_ascii_lowercase().as_str() {
                "ctrl" | "control" => &mut modifiers.ctrl,
                "alt" | "option" | "opt" => &mut modifiers.alt,
                "shift" => &mut modifiers.shift,
                "cmd" | "command" | "super" | "win" | "meta" => &mut modifiers.meta,
                "secondary" if os == Os::MacOs => &mut modifiers.meta,
                "secondary" => &mut modifiers.ctrl,
                _ => return Err(fail("unknown modifier")),
            };
            if *slot {
                return Err(fail("duplicate modifier"));
            }
            *slot = true;
            rest = &rest[i + 1..];
        }
        let key = match rest.to_ascii_lowercase().as_str() {
            "" => return Err(fail("missing key")),
            "enter" | "return" => Key::Enter,
            "escape" | "esc" => Key::Escape,
            "tab" => Key::Tab,
            "space" => Key::Character(' '),
            "backspace" => Key::Backspace,
            "delete" | "del" => Key::Delete,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "up" => Key::ArrowUp,
            "down" => Key::ArrowDown,
            "left" => Key::ArrowLeft,
            "right" => Key::ArrowRight,
            "insert" | "ins" => Key::INSERT,
            "menu" => Key::MENU,
            name if function_key(name) != Key::Unknown => function_key(name),
            _ => {
                let mut chars = rest.chars();
                match (chars.next(), chars.next()) {
                    (Some(c), None) => Key::Character(c),
                    _ => return Err(fail("unknown key name")),
                }
            }
        };
        Ok(Self::new(key, modifiers))
    }

    /// Formats for menus and tooltips: `⌘K` on macOS, `Ctrl+K` elsewhere.
    #[must_use]
    pub fn display(&self, os: Os) -> String {
        let m = self.modifiers;
        let mut out = String::new();
        let key = key_label(self.key, os);
        if os == Os::MacOs {
            for (on, glyph) in [(m.ctrl, "⌃"), (m.alt, "⌥"), (m.shift, "⇧"), (m.meta, "⌘")]
            {
                if on {
                    out.push_str(glyph);
                }
            }
            out.push_str(&key);
        } else {
            let meta = if os == Os::Windows { "Win" } else { "Super" };
            for (on, name) in [
                (m.ctrl, "Ctrl"),
                (m.alt, "Alt"),
                (m.shift, "Shift"),
                (m.meta, meta),
            ] {
                if on {
                    out.push_str(name);
                    out.push('+');
                }
            }
            out.push_str(&key);
        }
        out
    }
}

/// `f5` as a key; [`Key::Unknown`] for any other name.
fn function_key(name: &str) -> Key {
    name.strip_prefix('f')
        .and_then(|n| n.parse().ok())
        .map_or(Key::Unknown, Key::function)
}

fn key_label(key: Key, os: Os) -> String {
    if let Some(n) = key.function_number() {
        return format!("F{n}");
    }
    let mac = os == Os::MacOs;
    let pick = |glyph: &str, name: &str| (if mac { glyph } else { name }).to_owned();
    match key {
        Key::Character(' ') => "Space".to_owned(),
        Key::INSERT => "Insert".to_owned(),
        Key::MENU => "Menu".to_owned(),
        Key::Character(c) => c.to_uppercase().collect(),
        Key::Enter => pick("↩", "Enter"),
        Key::Escape => "Esc".to_owned(),
        Key::Tab => pick("⇥", "Tab"),
        Key::Backspace => pick("⌫", "Backspace"),
        Key::Delete => pick("⌦", "Delete"),
        Key::Home => pick("↖", "Home"),
        Key::End => pick("↘", "End"),
        Key::PageUp => pick("⇞", "PageUp"),
        Key::PageDown => pick("⇟", "PageDown"),
        Key::ArrowLeft => pick("←", "Left"),
        Key::ArrowRight => pick("→", "Right"),
        Key::ArrowUp => pick("↑", "Up"),
        Key::ArrowDown => pick("↓", "Down"),
        Key::Unknown => "?".to_owned(),
    }
}

/// Parses a whitespace-separated keystroke sequence such as `cmd-k cmd-s`.
///
/// # Errors
/// Fails on an empty sequence or any malformed keystroke.
pub fn parse_keystrokes(input: &str) -> Result<Vec<Keystroke>, KeyBindingError> {
    parse_keystrokes_for(input, Os::current())
}

/// Like [`parse_keystrokes`], resolving the `secondary` alias for `os`.
///
/// # Errors
/// Fails on an empty sequence or any malformed keystroke.
pub fn parse_keystrokes_for(input: &str, os: Os) -> Result<Vec<Keystroke>, KeyBindingError> {
    let sequence = input
        .split_whitespace()
        .map(|k| Keystroke::parse_for(k, os))
        .collect::<Result<Vec<_>, _>>()?;
    if sequence.is_empty() {
        return Err(KeyBindingError::InvalidKeystroke {
            input: input.to_owned(),
            reason: "empty keystroke sequence".to_owned(),
        });
    }
    Ok(sequence)
}

/// Formats a sequence for display, e.g. `⌘K ⌘S` (macOS) or `Ctrl+K Ctrl+S`.
#[must_use]
pub fn format_keystrokes(sequence: &[Keystroke], os: Os) -> String {
    sequence
        .iter()
        .map(|k| k.display(os))
        .collect::<Vec<_>>()
        .join(" ")
}
