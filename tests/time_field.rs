//! Typing, suggestion choice and recovery in a local time field.
#[path = "schedule/input.rs"]
mod schedule;
use rusty_gui::{platform::headless::HeadlessHost, *};
use schedule::*;

fn field(twelve: bool) -> TimeField {
    TimeField::new(locale::Formats::for_tag("en-US").with_hour12(twelve)).with_label("Start time")
}
fn type_value(h: &mut HeadlessHost<TimeField>, text: &str) {
    assert!(
        h.perform_accessibility_action(h.widget.id(), &AccessAction::SetValueText(text.into()))
            .handled
    );
    h.layout();
}
#[test]
fn arbitrary_minutes_and_invalid_edits_do_not_round_or_lose_a_time() {
    for twelve in [true, false] {
        let mut h = HeadlessHost::new(field(twelve), Theme::default_light(), 320, 480, 2., true);
        for (text, minute) in [("12 am", 0), ("12 pm", 720), ("13:07", 787)] {
            type_value(&mut h, text);
            key(&mut h, Key::Enter);
            assert_eq!(h.widget.take_commit(), Some(minute));
            assert_eq!(
                h.widget.draft(),
                locale::Formats::for_tag("en-US")
                    .with_hour12(twelve)
                    .minutes(minute)
            );
        }
        type_value(&mut h, "25:70");
        key(&mut h, Key::Tab);
        assert!(h.widget.is_invalid());
        assert_eq!(h.widget.time(), Some(787));
        assert_eq!(h.widget.take_commit(), None);
        type_value(&mut h, "21:22");
        key(&mut h, Key::Enter);
        assert_eq!(h.widget.time(), Some(1282));
        assert!(!h.widget.is_invalid());
    }
}
#[test]
fn nearest_choice_keeps_caret_and_escape_preserves_the_draft_first() {
    let mut w = field(false).with_step(20);
    w.set_time(720);
    let mut h = HeadlessHost::new(w, Theme::default_dark(), 320, 500, 2., true);
    type_value(&mut h, "13:07");
    key(&mut h, Key::ArrowDown);
    assert_eq!(h.widget.active_time(), Some(780));
    assert!(h.widget.ime_cursor_rect(&h.context()).is_some());
    key(&mut h, Key::ArrowDown);
    assert_eq!(h.widget.active_time(), Some(800));
    key(&mut h, Key::Escape);
    assert!(!h.widget.is_open());
    assert_eq!(h.widget.draft(), "13:07");
    key(&mut h, Key::Escape);
    assert_eq!(h.widget.draft(), "12:00");
}
#[test]
fn touch_and_mouse_can_choose_visible_times_in_both_themes() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let mut h = HeadlessHost::new(field(false), theme.clone(), 320, 470, 2., compact);
            let button = h
                .layout()
                .children
                .into_iter()
                .find(|c| c.label == "Choose time")
                .unwrap();
            tap(&mut h, button.bounds.center(), compact);
            assert!(h.widget.is_open());
            check(&mut h);
            let menu = h.layout().children.pop().unwrap();
            assert!(menu.bounds.height <= 220.);
            let row = menu.children[1].bounds;
            tap(&mut h, row.center(), compact);
            assert_eq!(h.widget.take_commit(), Some(15));
            check(&mut h);
            assert!(
                h.perform_accessibility_action(button.id, &AccessAction::Press)
                    .handled
            );
            assert!(h.widget.is_open());
        }
    }
}

#[test]
fn an_invalid_draft_survives_leaving_the_field_and_an_accessible_choice_repairs_it() {
    let mut h = HeadlessHost::new(field(false), Theme::default_light(), 390, 410, 2., true);
    type_value(&mut h, "25:01");
    h.dispatch(&Event::FocusLost);
    assert!(h.widget.is_invalid());
    assert_eq!(h.widget.draft(), "25:01");
    h.dispatch(&Event::FocusGained);
    key(&mut h, Key::ArrowDown);
    let menu = h.layout().children.pop().unwrap();
    assert!(
        h.perform_accessibility_action(menu.children[0].id, &AccessAction::Press)
            .handled
    );
    assert_eq!(h.widget.take_commit(), Some(0));
    assert!(!h.widget.is_invalid());
}

#[test]
fn editing_a_draft_dismisses_the_old_suggestion_before_enter() {
    let mut h = HeadlessHost::new(field(false), Theme::default_light(), 390, 410, 2., true);
    type_value(&mut h, "13:07");
    key(&mut h, Key::End);
    key(&mut h, Key::ArrowDown);
    key(&mut h, Key::Backspace);
    assert!(!h.widget.is_open());
    h.dispatch(&Event::TextInput("9".into()));
    key(&mut h, Key::Enter);
    assert_eq!(h.widget.take_commit(), Some(789));
}

/// "20:00" ended as "20:0" with larger letters.
#[test]
fn the_longest_time_fits_with_large_letters() {
    for twelve in [true, false] {
        for scale in [1., 1.25, 1.75] {
            let mut theme = Theme::default_light();
            theme.type_scale.copy *= scale;
            theme.type_scale.copy_lg *= scale;
            for compact in [true, false] {
                let mut w = field(twelve);
                w.set_time(1200);
                let mut h = HeadlessHost::new(w, theme.clone(), 600, 60, 1., compact)
                    .with_padding(Insets::ZERO);
                let room = Constraints::loose(Size::new(600., 60.));
                let width = h.widget.measure(room, &h.context()).width;
                h.width = width as u32;
                let input = h.layout().children[0].bounds;
                let s = theme.spacing;
                let size = if compact {
                    theme.type_scale.copy_lg
                } else {
                    theme.type_scale.copy
                };
                let words = font::measure_text(h.widget.draft(), size, FontWeight::Regular).width;
                assert!(
                    words + s.s3 * 2. <= input.width,
                    "{scale} {compact} {width}"
                );
            }
        }
    }
}
