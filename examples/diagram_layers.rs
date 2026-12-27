//! A diagram with a plain text overlay.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    let src = r##"<svg viewBox="0 0 280 100"><path d="M40 70 H240" stroke="currentColor" stroke-width="2"/><circle cx="40" cy="70" r="5" fill="currentColor"/><circle cx="240" cy="70" r="5" fill="currentColor"/><text x="140" y="45" font-size="16" text-anchor="middle">Oxford <tspan>to London</tspan></text><image x="134" y="64" width="12" height="12" href="#station"/></svg>"##;
    let doc = std::sync::Arc::new(SvgDocument::parse(src).map_err(|e| e.to_string())?);
    let labels = SvgLabels::parse(src, src.len())?;
    let layer = SvgRasterLayer::parse(src, src.len(), 64)?;
    widget_demo::show("Route", 220, |t| {
        let mut layer = layer.clone();
        let pixels = rusty_gui::image::ImageData::from_solid(8, 8, data_color(t, 1));
        layer.resolve("station", pixels.into());
        Svg::new(doc.clone(), "Oxford to London with one stop")
            .with_rasters(layer)
            .with_labels(labels.clone())
    })
}
