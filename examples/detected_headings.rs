//! A contents list from extracted pages without a native outline.
mod widget_demo;
use rusty_gui::{
    pdf::{DetectedHeadings, PdfLetter, PdfText},
    prelude::*,
};
fn main() -> Result<(), String> {
    widget_demo::show("Detected headings", 260, |_| {
        let mut scan = DetectedHeadings::default();
        for (page, title) in ["Introduction", "Field observations", "Conclusions"]
            .into_iter()
            .enumerate()
        {
            let mut text = title.to_owned();
            let mut letters = vec![PdfLetter {
                range: 0..title.len(),
                rect: Rect::new(30., 40., 160., 20.),
            }];
            for word in ["Observations", "from", "the", "field"] {
                let start = text.len();
                text.push_str(word);
                letters.push(PdfLetter {
                    range: start..text.len(),
                    rect: Rect::new(start as f32 * 5., 80., 40., 11.),
                });
            }
            scan.push(page, &PdfText::new(text, letters));
        }
        let rows = scan
            .candidates()
            .into_iter()
            .map(|h| {
                ListRowItem::new(h.page.to_string(), h.title)
                    .with_meta(format!("Page {}", h.page + 1))
            })
            .collect();
        Column::new()
            .push(Text::new("Detected headings"))
            .push_sized(
                List::new(rows).with_label("Detected headings"),
                Sizing::fill(),
            )
    })
}
