//! Headings inferred from extracted glyphs.
use rusty_gui::{Rect, pdf::*};
fn page(title: &str) -> PdfText {
    let mut letters = vec![];
    let mut text = String::new();
    for (line, y, size) in [
        ("Annual review", 5., 18.),
        (title, 60., 20.),
        (
            "The first paragraph is considerably longer than the heading.",
            100.,
            11.,
        ),
        ("23", 740., 18.),
    ] {
        for (x, c) in line.chars().enumerate() {
            let start = text.len();
            text.push(c);
            letters.push(PdfLetter {
                range: start..text.len(),
                rect: Rect::new(x as f32 * size, y, size, size),
            });
        }
    }
    PdfText::new(text, letters)
}
#[test]
fn two_pages_exclude_the_running_title_and_folio() {
    let mut scan = DetectedHeadings::default();
    scan.push(0, &page("Résumé"));
    scan.push(1, &page("Schedule"));
    scan.push(2, &PdfText::default());
    let found = scan.candidates();
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].title, "Résumé");
    assert_eq!((found[1].page, found[1].top, found[1].depth), (1, 60., 0));
    scan.reset();
    assert!(scan.candidates().is_empty());
    let native = PdfHeading {
        title: "Contents".into(),
        depth: 0,
        target: None,
    };
    assert!(DetectedHeadings::fallback(&[native]).is_none());
}
