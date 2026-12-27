//! Notes attached to passages in the bundled reading sample.
use rusty_gui::{
    PdfMark, PdfView, Tone,
    pdf::{PdfDocument, PdfReader},
};

pub fn annotated(bytes: &[u8]) -> PdfView {
    let mut view = PdfView::new(PdfReader::from_bytes(bytes.to_vec()));
    if let Ok(doc) = PdfDocument::open(bytes.to_vec()) {
        let mut marks = Vec::new();
        for (page, words, title) in [
            (0, "Lagoon", "Field guide"),
            (2, "the sea fills", "Check the tide table"),
        ] {
            let Some(text) = doc.text(page) else { continue };
            if let Some(range) = text.find(words).first() {
                let lines = text.rects(range.clone());
                marks.push(
                    PdfMark::new(page as u64, page, lines.clone(), title)
                        .with_author("Ada Lovelace"),
                );
                if page == 2 {
                    marks
                        .push(PdfMark::new(10, page, lines, "Add a diagram").with_tone(Tone::Info));
                }
            }
        }
        view.set_marks(marks);
    }
    view
}
