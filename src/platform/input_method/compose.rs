//! Dead keys and compose sequences, read by `libxkbcommon` from the person's own Compose file
//! (`XCOMPOSEFILE`, `~/.XCompose`, or the one of the locale).

use crate::platform::synth::dl::dynamic_api;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::null_mut;

type Raw = *mut c_void;

dynamic_api! {
    struct Api in [c"libxkbcommon.so.0", c"libxkbcommon.so"] {
        xkb_context_new: fn(c_int) -> Raw;
        xkb_context_unref: fn(Raw);
        xkb_context_set_log_level: fn(Raw, c_int);
        xkb_compose_table_new_from_locale: fn(Raw, *const c_char, c_int) -> Raw;
        xkb_compose_table_unref: fn(Raw);
        xkb_compose_state_new: fn(Raw, c_int) -> Raw;
        xkb_compose_state_unref: fn(Raw);
        xkb_compose_state_feed: fn(Raw, u32) -> c_int;
        xkb_compose_state_reset: fn(Raw);
        xkb_compose_state_get_status: fn(Raw) -> c_int;
        xkb_compose_state_get_utf8: fn(Raw, *mut c_char, usize) -> c_int;
    }
}

const MULTI_KEY: u32 = 0xff20;

/// What a key did to the sequence.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Not part of any sequence.
    Pass,
    /// A sequence is under way. This text stands for what was typed so far.
    Pending(String),
    /// The sequence is complete and types this text.
    Done(String),
    /// The key cannot continue the sequence. The text is the accents typed before it, empty for a
    /// sequence that began with the Compose key.
    Broken(String),
}

/// One person's compose table and the sequence being typed.
pub(super) struct Compose {
    api: Api,
    state: Raw,
    /// Stands for the keys of the unfinished sequence.
    shown: String,
    /// The sequence began with the Compose key.
    explicit: bool,
}

// Safety: made on a worker, then used by the event loop only. Nothing in it belongs to a thread.
unsafe impl Send for Compose {}

impl Compose {
    pub(super) fn load() -> Option<Self> {
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty())
            .unwrap_or_default();
        Self::for_locale(&locale)
    }

    pub(super) fn for_locale(locale: &str) -> Option<Self> {
        let api = Api::load().ok()?;
        // The table of a locale without UTF-8 lacks most sequences. A window shows any text.
        let lower = locale.to_ascii_lowercase();
        let own = (lower.contains("utf-8") || lower.contains("utf8")).then_some(locale);
        // Safety: every object is checked for null and released once. The state keeps the table
        // alive and the table the context.
        unsafe {
            let context = (api.xkb_context_new)(0);
            if context.is_null() {
                return None;
            }
            // A missing file is no news for the terminal the app was started from. 10 = critical.
            (api.xkb_context_set_log_level)(context, 10);
            let state = own
                .into_iter()
                .chain(["en_US.UTF-8"])
                .find_map(|locale| {
                    let locale = CString::new(locale).ok()?;
                    let table =
                        (api.xkb_compose_table_new_from_locale)(context, locale.as_ptr(), 0);
                    if table.is_null() {
                        return None;
                    }
                    let state = (api.xkb_compose_state_new)(table, 0);
                    (api.xkb_compose_table_unref)(table);
                    (!state.is_null()).then_some(state)
                })
                .unwrap_or(null_mut());
            (api.xkb_context_unref)(context);
            (!state.is_null()).then_some(Self {
                api,
                state,
                shown: String::new(),
                explicit: false,
            })
        }
    }

    pub(super) fn pending(&self) -> bool {
        !self.shown.is_empty()
    }

    pub(super) fn reset(&mut self) {
        self.shown.clear();
        // Safety: a live state.
        unsafe { (self.api.xkb_compose_state_reset)(self.state) };
    }

    /// Feeds one pressed key. `typed` is what the key types by itself.
    pub(super) fn feed(&mut self, symbol: u32, typed: Option<char>) -> Step {
        // Safety: a live state, and a buffer with its length.
        let (status, text) = unsafe {
            if (self.api.xkb_compose_state_feed)(self.state, symbol) == 0 {
                return Step::Pass; // A modifier, which belongs to no sequence.
            }
            let mut bytes = [0 as c_char; 256];
            (self.api.xkb_compose_state_get_utf8)(self.state, bytes.as_mut_ptr(), bytes.len());
            // The library always ends the text with a zero byte inside the buffer.
            let text = CStr::from_ptr(bytes.as_ptr())
                .to_string_lossy()
                .into_owned();
            ((self.api.xkb_compose_state_get_status)(self.state), text)
        };
        match status {
            1 => {
                if self.shown.is_empty() {
                    self.explicit = symbol == MULTI_KEY;
                }
                self.shown.push(accent(symbol).or(typed).unwrap_or('·'));
                Step::Pending(self.shown.clone())
            }
            2 => {
                self.reset();
                Step::Done(text)
            }
            3 => {
                let shown = std::mem::take(&mut self.shown);
                self.reset();
                Step::Broken(if self.explicit { String::new() } else { shown })
            }
            _ => Step::Pass,
        }
    }
}

impl Drop for Compose {
    fn drop(&mut self) {
        // Safety: released once.
        unsafe { (self.api.xkb_compose_state_unref)(self.state) };
    }
}

/// The accent of a dead key by itself.
fn accent(symbol: u32) -> Option<char> {
    const ACCENTS: [char; 23] = [
        '`', '´', '^', '~', '¯', '˘', '˙', '¨', '˚', '˝', 'ˇ', '¸', '˛', 'ͺ', '゛', '゜', '.', 'ˀ',
        'ʼ', '/', '᾿', '῾', '˵',
    ];
    ACCENTS.get(symbol.checked_sub(0xfe50)? as usize).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACUTE: u32 = 0xfe51;

    #[test]
    fn dead_keys_and_compose_sequences_type_their_letter() {
        // Only a computer without a desktop has no compose tables.
        let Some(mut compose) = Compose::for_locale("de_DE.UTF-8") else {
            return;
        };
        let pending = |s: &str| Step::Pending(s.into());
        assert_eq!(compose.feed('a' as u32, Some('a')), Step::Pass);
        assert_eq!(compose.feed(ACUTE, None), pending("´"));
        assert!(compose.pending());
        assert_eq!(compose.feed(0xffe1, None), Step::Pass, "Shift");
        assert_eq!(compose.feed('E' as u32, Some('E')), Step::Done("É".into()));
        // Two accents, as Vietnamese needs.
        compose.feed(0xfe52, None);
        assert_eq!(compose.feed(ACUTE, None), pending("^´"));
        assert_eq!(compose.feed('a' as u32, Some('a')), Step::Done("ấ".into()));
        // Compose, o, e.
        assert_eq!(compose.feed(MULTI_KEY, None), pending("·"));
        assert_eq!(compose.feed('o' as u32, Some('o')), pending("·o"));
        assert_eq!(compose.feed('e' as u32, Some('e')), Step::Done("œ".into()));
        assert!(!compose.pending());
    }

    #[test]
    fn an_accent_that_fits_no_letter_is_not_lost() {
        let Some(mut compose) = Compose::for_locale("C") else {
            return;
        };
        compose.feed(ACUTE, None);
        assert_eq!(
            compose.feed('q' as u32, Some('q')),
            Step::Broken("´".into())
        );
        assert!(!compose.pending());
        compose.feed(MULTI_KEY, None);
        assert_eq!(compose.feed(0xff1b, None), Step::Broken(String::new()));
        assert_eq!(compose.feed('a' as u32, Some('a')), Step::Pass);
    }
}
