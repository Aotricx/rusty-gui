//! Lossless source indexing and revision checks.
#![allow(clippy::unwrap_used)]
use rusty_gui::markdown::{SourceBlocks, SourceKind::*};

#[test]
fn source_survives_a_replacement_and_its_inverse() {
    let source = "\u{feff}::: unknown\r\n\t<x>　\r\n\r\n  # Café  \r\n\r\n- [X] done\r\n+ next\n> line\n> two\n\ntext\nsoft\n";
    let mut doc = SourceBlocks::parse(source);
    let blocks: Vec<_> = doc
        .blocks()
        .iter()
        .map(|b| (b.kind, &source[b.range.clone()]))
        .collect();
    assert_eq!(
        blocks,
        [
            (Opaque, "\u{feff}::: unknown"),
            (Opaque, "\t<x>　"),
            (Heading, "  # Café  "),
            (Task, "- [X] done"),
            (List, "+ next"),
            (Quote, "> line\n> two"),
            (Paragraph, "text\nsoft")
        ]
    );
    let start = source.find('é').unwrap();
    assert_eq!(doc.at(start), Some(2));
    assert!(doc.replace(start + 1..start + 2, "oops").is_none());
    assert!(doc.replace(0..source.len() + 1, "oops").is_none());
    let stale = doc.plan(0..0, "a").unwrap();
    let edit = doc.replace(start..start + 2, "e").unwrap();
    assert!(!doc.apply(&stale));
    assert_eq!(doc.source(), source.replace('é', "e"));
    assert!(doc.apply(&edit.inverse()));
    assert_eq!(doc.source(), source);
}
#[test]
fn tables_and_fences_own_their_interior_blank_lines_and_markers() {
    let doc = SourceBlocks::parse(
        "a|b\r\n:-|-:\r\n1|2\r\n\r\n~~~~\n~~~\n\n# still code\n~~~~\n\x60\x60\x60rs\n# open\n",
    );
    assert_eq!(
        doc.blocks().iter().map(|b| b.kind).collect::<Vec<_>>(),
        [Table, Fence, Fence]
    );
    assert_eq!(
        &doc.source()[doc.blocks()[1].range.clone()],
        "~~~~\n~~~\n\n# still code\n~~~~"
    );
    assert_eq!(doc.at(doc.source().len()), Some(2));
}
#[test]
fn empty_and_large_documents_have_an_insertion_point_at_the_tail() {
    let mut doc = SourceBlocks::parse("");
    assert_eq!(doc.at(0), None);
    doc.replace(0..0, &"- row\n".repeat(100_000)).unwrap();
    assert_eq!(doc.at(doc.source().len()), Some(99_999));
    assert_eq!(doc.at(3), Some(0));
}
