//! Readable alternatives keep structure and safe destinations.
use rusty_gui::richtext::{Block, BlockKind, Doc, Marks, Run, plain};

#[test]
fn links_are_grouped_across_style_changes_and_unsafe_destinations_are_omitted() {
    let link = "https://example.com/notes";
    let run = |text: &str, bold: bool, url: &str| Run {
        text: text.into(),
        marks: Marks {
            bold,
            link: Some(url.into()),
            ..Marks::default()
        },
    };
    let mut b = Block::new(BlockKind::Paragraph);
    b.runs = vec![
        run("Read ", false, link),
        run("this", true, link),
        run(" or ", false, "javascript:bad"),
        run(link, false, link),
    ];
    let doc = Doc::from_blocks(vec![b]);
    assert_eq!(
        plain::render(&doc, Default::default()),
        format!("Read this <{link}> or {link}")
    );
    assert_eq!(
        plain::render(
            &doc,
            plain::Options {
                include_links: false
            }
        ),
        format!("Read this or {link}")
    );
}

#[test]
fn paragraphs_lists_mentions_and_images_make_sense_without_markup() {
    use BlockKind::*;
    let mut item = Block::plain(Numbered, "@Ada");
    item.runs[0].marks.mention = Some("person-1".into());
    let mut nested = Block::plain(Bullet, "école");
    nested.indent = 1;
    let image = |alt: &str| {
        Block::new(Image {
            src: "picture".into(),
            alt: alt.into(),
        })
    };
    let doc = Doc::from_blocks(vec![
        Block::plain(Paragraph, "東京\n日本"),
        Block::plain(Quote, "one\ntwo"),
        item,
        nested,
        Block::new(Numbered),
        Block::plain(Task { checked: true }, "Done"),
        image("A garden"),
        image(""),
    ]);
    assert_eq!(
        plain::render(&doc, Default::default()),
        "東京\n日本\n\n> one\n> two\n\n1. @Ada\n  - école\n2. \n- [x] Done\n\nA garden\n\n[Image]"
    );
    assert_eq!(plain::render(&Doc::default(), Default::default()), "");
}

#[test]
fn long_numbered_documents_keep_the_last_item() {
    let doc = Doc::from_blocks(vec![Block::plain(BlockKind::Numbered, "entry"); 100_000]);
    assert!(plain::render(&doc, Default::default()).ends_with("\n100000. entry"));
}
