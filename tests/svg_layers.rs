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
