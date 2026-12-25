//! The selection of text that an application draws itself, on a touch screen.
use crate::{
    Color, Rect,
    input::marks::{Marks, report, set_color},
};

/// Tells a touch screen where the selection of text that you draw yourself begins and ends, so that
/// a finger gets what it gets in every other text: handles at both ends, the magnifier and a menu to
/// copy. Without a touch screen it does nothing. The text widgets of this library do it themselves,
/// and [`TextLayout::mark`] does it for one layout.
///
/// Call it while painting, for the widget that has the focus, and only while something is selected
/// or a caret shows. The last call of a frame counts. `anchor` is the end that stays when the
/// selection grows and `head` the one that moves, each as the caret that would stand there: its
/// place and height in the window. An end that is scrolled away keeps its place outside of `clip`,
/// the part of the window that shows the text. With `editable` the menu can also cut and paste.
///
/// The widget selects as it does for a mouse. A held finger needs [`CursorIcon::Text`] over the
/// text, and arrives as a press and an [`Event::MultiClick`] of two, which selects a word. A finger
/// on a handle presses at the end that stays and moves from there. The menu copies with
/// the shortcut for it, which the widget answers as it does on a computer.
///
/// [`TextLayout::mark`]: crate::text::TextLayout::mark
/// [`CursorIcon::Text`]: crate::input::CursorIcon::Text
/// [`Event::MultiClick`]: crate::Event::MultiClick
pub fn mark_selection(anchor: Rect, head: Rect, clip: Rect, editable: bool) {
    report(Marks {
        anchor,
        head,
        clip,
        editable,
    });
}

/// Gives the handles of a selection a color, for every text of the window. Without it they have
/// the accent of the host's theme. Call it while painting, in an application that wears another
/// theme than its host. It counts for that frame.
pub fn mark_color(color: Color) {
    set_color(Some(color));
}
