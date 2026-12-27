//! A diagram with a plain text overlay.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    let src = r#"<svg viewBox="0 0 280 100"><path d="M40 70 H240" stroke="currentColor" stroke-width="2"/><circle cx="40" cy="70" r="5" fill="currentColor"/><circle cx="240" cy="70" r="5" fill="currentColor"/><text x="140" y="45" font-size="16" text-anchor="middle">Oxford <tspan>to London</tspan></text></svg>"#;
    let doc = std::sync::Arc::new(SvgDocument::parse(src).map_err(|e| e.to_string())?);
    let labels = SvgLabels::parse(src, src.len())?;
    widget_demo::show("Route", 220, |_| {
        Svg::new(doc.clone(), "Oxford to London").with_labels(labels.clone())
    })
}
