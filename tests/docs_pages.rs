//! What the builder of the documentation site makes of a page.
#[path = "../examples/docs/markdown.rs"]
#[allow(dead_code)]
mod markdown;

/// A doc test hides some of its lines, and a reader must not see them. Attributes stay.
#[test]
fn a_reader_does_not_see_the_hidden_lines_of_an_example() {
    let code = "# use rusty_gui::prelude::*;\n#[derive(Debug)]\nstruct Hall;\n#\n  # let _ = 1;\n#![allow(unused)]\n## kept";
    let page = markdown::code_block("rust,no_run", code);
    for gone in ["prelude", "= 1", "##"] {
        assert!(!page.contains(gone), "{gone} in {page}");
    }
    for kept in ["derive", "Hall", "allow", "# kept"] {
        assert!(page.contains(kept), "{kept} is not in {page}");
    }
    // In a shell this is a comment for the reader.
    assert!(markdown::code_block("sh", "# Build it\nmake").contains("Build it"));
}
