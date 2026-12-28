use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn mount<W: Widget>(widget: W) -> HeadlessHost<W> {
    let mut h = HeadlessHost::new(widget, Theme::default_dark(), 340, 360, 1., false)
        .with_padding(Insets::all(0.));
    h.layout();
    h
}
fn says<W: Widget>(h: &mut HeadlessHost<W>, text: &str) -> bool {
    h.layout();
    h.accessibility_tree()
        .iter()
        .any(|n| n.label.contains(text))
}

#[test]
fn parcel_follows_scans_and_stops_at_delivery() {
    let mut scan = ParcelScan {
        stops: ["Depot", "Park", "Home"].map(String::from).into(),
        position: 1.2,
        time: "16:20".into(),
        stage: ParcelStage::Delayed,
    };
    let mut h = mount(ParcelRoute::new(scan.clone()));
    assert!(says(&mut h, "Delayed") && says(&mut h, "Park"));
    scan.stage = ParcelStage::Delivered;
    h.widget.update(scan);
    assert!(says(&mut h, "Delivered") && says(&mut h, "Home"));
    assert!(h.widget.wants_tick());
    for _ in 0..4 {
        h.step_tick(100.);
    }
    assert!(!h.widget.wants_tick());
    h.widget
        .set_state(GlanceState::Missing("Awaiting scan".into()));
    assert!(!says(&mut h, "Delivered"));
}
