//! Words are checked while a person types, with the dictionaries of the system.
//!
//! [`TextBox`](crate::TextBox), [`TextEditor`](crate::TextEditor) and
//! [`RichTextEditor`](crate::RichTextEditor) underline misspelled words when they hold sentences
//! ([`TextKind::Prose`](crate::TextKind::Prose) or [`TextKind::Message`](crate::TextKind::Message)).
//! A right click on such a word, a held finger or the menu key offers what the system suggests,
//! **Learn word** and **Ignore**. The window opens that menu itself, so an application has nothing
//! to do for it.
//!
//! | System | Checker | Learned words |
//! |---|---|---|
//! | macOS | `NSSpellChecker`, which recognizes the language of every sentence | Shared with every app |
//! | Windows | `ISpellChecker` for the languages of the person and their keyboards | Shared with every app |
//! | Linux | Enchant, else Hunspell, loaded when they are installed | Shared with their other users |
//! | Browser, phones | None. A page cannot ask for one, and a phone corrects in its keyboard | |
//!
//! Without a checker or a dictionary no word is underlined. Text never leaves the computer. It is
//! checked by paragraph on a thread of its own, and a paragraph is checked again only when it changed.
//!
//! Words that are not language stay unmarked: addresses, paths, names of files and functions,
//! anything in backticks, words with digits and words in capitals.

mod engine;
mod field;
#[cfg_attr(
    any(target_os = "macos", not(any(target_os = "linux", windows, test))),
    allow(dead_code)
)]
pub(crate) mod languages;
mod words;

#[cfg(target_os = "macos")]
pub(crate) use engine::has_window;
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub(crate) use engine::start_with_window;
pub(crate) use engine::{Suggesting, ignore, learn, suggest};
pub(crate) use field::{
    Passage, Spelling, Typed, any_marked, fenced, forget_marked, underline, with_theme,
};

use std::ops::Range;

/// Tells right words from wrong ones. The system brings its own. Give another to [`use_checker`],
/// for a test or for a language that the system does not know.
pub trait Checker {
    /// The misspelled words of `text`, as UTF-8 byte ranges in their order.
    fn misspelled(&mut self, text: &str) -> Vec<Range<usize>>;
    /// What could be meant by the word at `word` in `text`, the most likely first.
    fn suggestions(&mut self, text: &str, word: Range<usize>) -> Vec<String>;
    /// Takes `word` for right from now on.
    fn learn(&mut self, word: &str);
    /// Takes `word` for right until the program ends.
    fn ignore(&mut self, word: &str);
}

/// Turns checking on or off for every window. It is on at the start.
pub fn set_enabled(on: bool) {
    engine::set_enabled(on);
}

/// Whether words are checked, as [`set_enabled`] said last.
#[must_use]
pub fn is_enabled() -> bool {
    engine::is_enabled()
}

/// Whether there is a checker with a dictionary. `None` until the first text was checked, because
/// looking for the dictionaries takes a moment.
#[must_use]
pub fn is_available() -> Option<bool> {
    engine::is_available()
}

/// Lets `checker` check the fields of this thread instead of the system. It answers at once.
pub fn use_checker(checker: impl Checker + 'static) {
    engine::use_checker(Box::new(checker));
}

/// Lets the system check fields that no window shows, such as those of a
/// [`HeadlessHost`](crate::platform::headless::HeadlessHost), which are not checked otherwise so
/// that a picture is the same on every computer.
pub fn use_system_checker() {
    engine::use_system();
}

/// A misspelled word in a text value, see [`Semantics::misspelled`](crate::Semantics::misspelled).
#[derive(Clone, Debug, PartialEq)]
pub struct Misspelling {
    /// Its UTF-8 bytes in the value.
    pub range: Range<usize>,
    /// Where it shows, counted from the upper left corner of the element. A word that is broken
    /// over two lines has two parts.
    pub parts: Vec<crate::Rect>,
}
