//! Where a long code line is broken into rows.

use rusty_gui::code::wrap_breaks;

#[test]
fn an_indented_line_breaks_in_its_text_and_never_in_its_indent() {
    // The old break after the indent left the first row empty.
    assert_eq!(wrap_breaks("    abcdefghijkl", 10, 4), [10]);
    assert_eq!(wrap_breaks("\t  abcdefghijkl", 10, 4), [7]);
    // A space or a dash after the first word still wins.
    assert_eq!(wrap_breaks("    ab cdefghijkl", 10, 4), [7]);
    assert_eq!(wrap_breaks("    ab-cdefghijkl", 10, 4), [7]);
    // An indent wider than the row still moves on.
    assert_eq!(wrap_breaks("            ab", 5, 4), [5, 10]);
}
