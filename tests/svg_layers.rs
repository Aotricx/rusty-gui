//! Diagram overlays stay optional and never resolve network content.
use rusty_gui::{platform::headless::HeadlessHost, *};
#[test]
fn scaled_labels_keep_span_order_and_reject_position_lists() {
    let source = r#"<svg viewBox="0 0 100 50"><g font-size="8" text-anchor="middle"><text x="50" y="25">Ada &amp; <tspan>Grace</tspan></text><text x="1 2">Skipped</text></g></svg>"#;
    let doc = std::sync::Arc::new(SvgDocument::parse(source).unwrap());
    assert!(!doc.warnings().is_empty());
    let labels = SvgLabels::parse(source, source.len()).unwrap();
    assert_eq!(labels.text().collect::<Vec<_>>(), ["Ada & ", "Grace"]);
    assert!(!labels.warnings().is_empty());
    assert!(SvgLabels::parse(source, 10).is_err());
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = HeadlessHost::new(
                Svg::new(doc.clone(), "Ada and Grace").with_labels(labels.clone()),
                t.clone(),
                320,
                160,
                2.,
                compact,
            );
            assert!(h.audit().is_empty());
            assert_eq!(
                h.layout().semantics.unwrap().name.as_deref(),
                Some("Ada and Grace")
            );
            let blank = HeadlessHost::new(
                Svg::new(doc.clone(), "Empty"),
                t.clone(),
                320,
                160,
                2.,
                compact,
            )
            .render();
            assert!(blank.data != h.render().data);
        }
    }
}

#[test]
fn only_local_pixels_within_the_budget_reach_the_canvas() {
    let src = r##"<svg viewBox="0 0 100 100"><image x="25" y="25" width="50" height="50" href="#tile" preserveAspectRatio="xMidYMid slice"/><image width="100" height="100" href="https://example.com/a.png"/></svg>"##;
    let mut layer = SvgRasterLayer::parse(src, src.len(), 32).unwrap();
    assert_eq!(layer.keys().collect::<Vec<_>>(), ["tile"]);
    assert!(layer.warnings().any(|s| s.contains("local")));
    assert!(layer.warnings().any(|s| s.contains("unresolved")));
    let t = Theme::default_dark();
    let tile = |w| image::ImageData::from_solid(w, 4, t.palette.text).into();
    assert!(!layer.resolve("tile", tile(9)));
    assert!(!layer.resolve("other", tile(1)));
    assert!(layer.resolve("tile", tile(8)));
    assert!(!layer.warnings().any(|s| s.contains("unresolved")));
    let widget =
        Svg::new(SvgDocument::parse(src).unwrap().into(), "Light square").with_rasters(layer);
    let mut h = HeadlessHost::new(widget, t.clone(), 200, 200, 2., true).with_padding(Insets::ZERO);
    assert!(h.audit().is_empty());
    let p = h.render();
    assert_eq!(p.pixel(200, 200), t.palette.text);
    assert_ne!(p.pixel(50, 200), t.palette.text);
}
