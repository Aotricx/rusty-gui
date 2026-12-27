//! `MoodMeter`: words, values, faces, reasons and stillness.
mod character_kit;
use character_kit::*;
use rusty_gui::*;

#[test]
fn words_follow_the_value_on_both_scales() {
    let words = |scale| [0., 0.3, 0.5, 0.7, 1.].map(|v| MoodMeter::new(scale, v).word());
    assert_eq!(
        words(MoodScale::Confidence),
        ["Guessing", "Unsure", "Fairly sure", "Sure", "Certain"]
    );
    assert_eq!(
        words(MoodScale::Load),
        ["Free", "Light", "Busy", "Stretched", "Overloaded"]
    );
    for (given, kept) in [(f32::NAN, 0.), (-3., 0.), (9., 1.), (f32::INFINITY, 1.)] {
        assert_eq!(MoodMeter::new(MoodScale::Load, given).value(), kept);
    }
}

#[test]
fn every_step_has_its_own_face() {
    for scale in [MoodScale::Confidence, MoodScale::Load] {
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for step in 0..5 {
            let mut h = still(MoodMeter::new(scale, step as f32 * 0.2 + 0.1), 240, 60);
            let image = h.render();
            // The face alone, without word and bar.
            let face: Vec<u8> = (0..image.height)
                .flat_map(|y| (0..80).map(move |x| (x, y)))
                .flat_map(|(x, y)| {
                    let p = image.pixel(x, y);
                    [p.r, p.g, p.b]
                })
                .collect();
            for other in &seen {
                let differing = other.iter().zip(&face).filter(|(a, b)| a != b).count();
                assert!(differing > 60, "{scale:?} {step}: {differing}");
            }
            seen.push(face);
        }
    }
}

#[test]
fn a_new_value_eases_and_then_rests() {
    let mut h = host(MoodMeter::new(MoodScale::Confidence, 0.1), 240, 60);
    h.layout();
    assert!(!h.is_tick_armed());
    let before = pixels(&mut h);
    h.widget.set_value(0.9);
    h.layout();
    assert!(h.is_tick_armed());
    run(&mut h, 100.);
    assert_ne!(before, pixels(&mut h));
    run(&mut h, 400.);
    assert!(!h.is_tick_armed());
    let mut direct = host(MoodMeter::new(MoodScale::Confidence, 0.9), 240, 60);
    assert_eq!(pixels(&mut direct), pixels(&mut h));

    let mut h = still(MoodMeter::new(MoodScale::Confidence, 0.1), 240, 60);
    h.layout();
    h.widget.set_value(0.9);
    h.layout();
    assert!(!h.is_tick_armed());
}

fn explained() -> MoodMeter {
    MoodMeter::new(MoodScale::Confidence, 0.72).with_reasons([
        MoodReason::up("Three sources agree"),
        MoodReason::down("The newest one is from last spring"),
    ])
}

#[test]
fn reasons_open_by_pointer_keyboard_and_assistive_press() {
    let mut h = host(explained(), 300, 200);
    let at = node(&mut h, "Confidence").bounds.center();
    click(&mut h, at);
    assert_eq!(h.widget.take_toggled(), Some(true));
    assert_eq!(h.widget.take_toggled(), None);
    node(&mut h, "Raises it: Three sources agree");
    node(&mut h, "Lowers it: The newest one is from last spring");
    press(&mut h, Key::Enter);
    assert!(!h.widget.is_open());
    press(&mut h, Key::ArrowRight);
    assert!(h.widget.is_open());
    press(&mut h, Key::ArrowLeft);
    assert!(!h.widget.is_open());
    let id = h.widget.id();
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert!(h.widget.is_open());
    // Without reasons there is nothing to press.
    let mut plain = host(MoodMeter::new(MoodScale::Load, 0.5), 300, 200);
    let n = node(&mut plain, "Load");
    assert!(!n.interactive);
    click(&mut plain, n.bounds.center());
    assert_eq!(plain.widget.take_toggled(), None);
}

#[test]
fn assistive_technology_reads_word_and_percentage() {
    let mut h = host(MoodMeter::new(MoodScale::Load, 0.84), 300, 100);
    let n = node(&mut h, "Load");
    assert_eq!(value(&n), "Overloaded, 84%");
}

#[test]
fn audits_pass_everywhere() {
    audit_everywhere(&[180, 420], 300, || explained().with_open(true));
    audit_everywhere(&[180], 80, || MoodMeter::new(MoodScale::Load, 0.4));
}

#[test]
fn hostile_input_is_bounded() {
    let reasons = (0..50).map(|_| MoodReason::up("→é　\u{202E}word\n".repeat(500)));
    abuse(
        MoodMeter::new(MoodScale::Load, f32::NAN)
            .with_reasons(reasons)
            .with_open(true),
    );
}

#[test]
fn reasons_without_room_are_counted_and_nothing_spills() {
    let make = || {
        MoodMeter::new(MoodScale::Load, 0.7)
            .with_reasons((0..12).map(|n| MoodReason::up(format!("Reason number {n}"))))
            .with_open(true)
    };
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: false,
    };
    let room = Rect::new(0., 0., 300., 150.);
    let mut w = make();
    let root = w.layout(room, &ctx);
    let shown = root.children.len() - 2;
    assert!((1..12).contains(&shown));
    assert!(named(&root, &format!("{} more reasons", 12 - shown)).is_some());
    assert!(root.children.iter().all(|n| n.bounds.bottom() <= 150.5));
    let mut p = Pixmap::new(300, 300, 1.);
    w.paint(&mut p.canvas(), &ctx);
    let row = 300 * 4;
    assert!(p.data[151 * row..].iter().all(|b| *b == 0));
    // With all the room it asks for, every reason is spelled out.
    let mut h = host(make(), 300, 600);
    assert!(named(&h.layout(), "Raises it: Reason number 11").is_some());
}

#[test]
fn missing_reading_has_no_score_and_the_reason_stays_reachable() {
    let make = || {
        MoodMeter::unknown(MoodScale::Confidence)
            .with_reasons([MoodReason::down("No independent measurement")])
    };
    audit_everywhere(&[320, 390, 720], 180, make);
    for touch in [false, true] {
        let mut h = still(make(), 320, 180);
        h.compact = touch;
        let n = node(&mut h, "Confidence");
        assert_eq!(value(&n), "Unknown");
        click(&mut h, n.bounds.center());
        node(&mut h, "Lowers it: No independent measurement");
        press(&mut h, Key::Enter);
        assert!(!h.widget.is_open());
        h.widget.set_value(0.);
        assert_eq!(h.widget.reading(), Some(0.));
        h.widget.clear_reading();
        assert_eq!(h.widget.reading(), None);
        h.layout();
        assert!(!h.is_tick_armed());
    }
}
