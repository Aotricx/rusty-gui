//! Behavior, accessibility and geometry of `ComputerSteps`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use rusty_gui::scene::ImageData;
use std::sync::Arc;
use support::*;

fn screen(shade: u8) -> Arc<ImageData> {
    let (w, h) = (160_u32, 100_u32);
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let v = if y < 12 {
                60
            } else {
                shade.wrapping_add((x / 16) as u8)
            };
            px.extend([v, v, v.saturating_add(20), 255]);
        }
    }
    ImageData::new(w, h, px).expect("sized pixels").into()
}
fn steps() -> Vec<ComputerStep> {
    vec![
        ComputerStep::new(StepAction::Open("shop.example.com".into()))
            .with_image(screen(200))
            .with_note("Start at the order page"),
        ComputerStep::new(StepAction::Click("Orders".into()))
            .with_image(screen(180))
            .at(0.2, 0.3),
        ComputerStep::new(StepAction::Type("A-1042".into()))
            .with_image(screen(160))
            .at(0.7, 0.2),
        ComputerStep::new(StepAction::TypeHidden)
            .with_image(screen(140))
            .at(0.7, 0.4),
        ComputerStep::new(StepAction::Press("Enter".into())).with_image(screen(120)),
        ComputerStep::new(StepAction::Click("Refund".into()))
            .with_failed("The button did not react")
            .at(0.9, 0.9),
    ]
}
fn view() -> ComputerSteps {
    ComputerSteps::new(steps()).with_title("Refund order A-1042")
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("done", view);
    audit_all("live", || view().with_running(true));
    audit_all("first", || {
        let mut v = view().with_running(true);
        v.select(0);
        v
    });
    audit_all("empty", || ComputerSteps::new(vec![]));
    audit_all("starting", || ComputerSteps::new(vec![]).with_running(true));
    audit_all("extreme", || {
        ComputerSteps::new(
            (0..400)
                .map(|i| {
                    ComputerStep::new(StepAction::Type("x".repeat(3000))).at(f32::NAN, i as f32)
                })
                .collect(),
        )
        .with_title("title ".repeat(200))
    });
}

#[test]
fn steps_are_walked_with_the_keyboard_and_by_clicking_thumbnails() {
    let mut h = host(view());
    assert_eq!(h.widget.current(), Some(5), "it starts at the newest step");
    focus(&mut h);
    keys(&mut h, &[Key::ArrowLeft]);
    assert_eq!(h.widget.current(), Some(4));
    keys(&mut h, &[Key::Home]);
    assert_eq!(h.widget.current(), Some(0));
    keys(&mut h, &[Key::ArrowLeft, Key::ArrowRight, Key::ArrowRight]);
    assert_eq!(h.widget.current(), Some(2));
    keys(&mut h, &[Key::End]);
    assert_eq!(h.widget.current(), Some(5));
    while h.widget.take_event().is_some() {}
    click_on(&mut h, "Step 2, clicked “Orders”");
    assert_eq!(h.widget.current(), Some(1));
    assert_eq!(h.widget.take_event(), Some(ComputerStepsEvent::Selected(1)));
    click_on(&mut h, "Next step");
    assert_eq!(h.widget.current(), Some(2));
}

#[test]
fn playing_walks_to_the_end_and_stops() {
    let mut h = host(view());
    click_on(&mut h, "Play from the start");
    assert_eq!(h.widget.current(), Some(0));
    assert!(h.widget.is_playing());
    run(&mut h, 1700.);
    assert_eq!(h.widget.current(), Some(1));
    click_on(&mut h, "Pause");
    assert!(!h.widget.is_playing());
    run(&mut h, 2000.);
    assert_eq!(h.widget.current(), Some(1));
    assert_still(&mut h);
    click_on(&mut h, "Play");
    run(&mut h, 20_000.);
    assert_eq!(h.widget.current(), Some(5));
    assert!(!h.widget.is_playing());
    assert_still(&mut h);
}

#[test]
fn a_running_agent_is_followed_until_the_person_looks_back() {
    let mut h = host(view().with_running(true));
    h.widget
        .push(ComputerStep::new(StepAction::Scroll(Point::new(0., 1.))));
    fit(&mut h);
    assert_eq!(h.widget.current(), Some(6));
    keys_on(&mut h, &[Key::ArrowLeft]);
    h.widget.push(ComputerStep::new(StepAction::Look));
    fit(&mut h);
    assert_eq!(h.widget.current(), Some(5));
    click_on(&mut h, "Show the newest step");
    assert_eq!(h.widget.current(), Some(7));
    while h.widget.take_event().is_some() {}
    click_on(&mut h, "Stop the agent");
    assert_eq!(h.widget.take_event(), Some(ComputerStepsEvent::Stop));
    h.widget.set_running(false);
    fit(&mut h);
    assert!(find(&mut h, "Stop the agent").is_none());
}
fn keys_on<W: Widget>(h: &mut rusty_gui::platform::headless::HeadlessHost<W>, k: &[Key]) {
    focus(h);
    keys(h, k);
}

#[test]
fn a_screen_reader_hears_every_step_and_hidden_text_stays_hidden() {
    let mut h = host(view());
    let all = names(&mut h).join("\n");
    assert!(all.contains("Step 4, typed hidden text"), "{all}");
    assert!(all.contains("Step 3, typed “A-1042”"));
    assert!(
        find(
            &mut h,
            "Step 6 of 6, clicked “Refund”. Failed: The button did not react"
        )
        .is_some(),
        "{all}"
    );
}

#[test]
fn reduced_motion_steps_without_gliding() {
    let mut h = reduced(view());
    assert_still(&mut h);
    click_on(&mut h, "Play from the start");
    // Playing is the person's own request and still advances, one still picture after another.
    let a = h.render();
    run(&mut h, 800.);
    assert!(same_pixels(&a, &h.render()));
    run(&mut h, 1000.);
    assert_eq!(h.widget.current(), Some(1));
}

#[test]
fn pictures_stay_on_the_gpu() {
    assert_gpu(&mut host(view()));
}
