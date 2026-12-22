//! Behavior, accessibility and geometry of `ImageGeneration`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use rusty_gui::scene::ImageData;
use rusty_gui::{AccessRole, AccessValue};
use std::sync::Arc;
use support::*;

fn picture(seed: u8, w: u32, h: u32) -> Arc<ImageData> {
    let mut px = Vec::new();
    for y in 0..h {
        for x in 0..w {
            px.extend([
                (x * 255 / w.max(1)) as u8,
                (y * 255 / h.max(1)) as u8,
                seed,
                255,
            ]);
        }
    }
    Arc::new(ImageData::new(w, h, px).unwrap())
}
fn drawing(progress: f32) -> ImageGeneration {
    ImageGeneration::new("A lighthouse on a cliff at dusk, soft light")
        .with_state(ImageGenerationState::Drawing(progress))
        .with_steps(30)
        .with_details("1024 × 1024 · seed 4711")
}
fn done(n: u8) -> ImageGeneration {
    let mut g = drawing(1.);
    g.finish((0..n).map(|i| picture(i * 60, 96, 96)).collect());
    g
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("waiting", || ImageGeneration::new("A cat"));
    audit_all("drawing", || drawing(0.4));
    audit_all("preview", || drawing(0.4).with_preview(picture(9, 32, 32)));
    audit_all("done one", || done(1));
    audit_all("done four", || done(4));
    audit_all("stopped", || {
        drawing(0.4).with_state(ImageGenerationState::Stopped)
    });
    audit_all("failed", || {
        drawing(0.4).with_state(ImageGenerationState::Failed(
            "The prompt was refused: ".repeat(12),
        ))
    });
    audit_all("long prompt", || {
        ImageGeneration::new("word ".repeat(400)).with_aspect(f32::NAN)
    });
    audit_all("wide", || drawing(0.7).with_aspect(9.));
    audit_all("tall", || drawing(0.7).with_aspect(0.01));
}

#[test]
fn progress_is_announced_and_a_stop_is_reported() {
    let mut h = host(drawing(0.4));
    let bar = node(&mut h, "Drawing");
    assert_eq!(bar.access_role, AccessRole::ProgressBar);
    let Some(AccessValue::Number { now, text, .. }) = bar.value else {
        panic!("no value")
    };
    assert!((now - 0.4).abs() < 1e-6);
    assert_eq!(text.as_deref(), Some("Step 12 of 30"));
    click_on(&mut h, "Stop");
    assert_eq!(h.widget.take_event(), Some(ImageGenerationEvent::Stop));
    h.widget.set_state(ImageGenerationState::Stopped);
    click_on(&mut h, "Try again");
    assert_eq!(h.widget.take_event(), Some(ImageGenerationEvent::Retry));
}

#[test]
fn progress_never_runs_backwards_or_out_of_range() {
    let mut g = drawing(0.5);
    g.set_progress(0.3);
    assert_eq!(g.progress(), 0.5);
    g.set_progress(f32::NAN);
    g.set_progress(7.);
    assert_eq!(g.progress(), 1.);
    g.set_state(ImageGenerationState::Drawing(0.));
    assert_eq!(g.progress(), 0., "a new attempt starts over");
}

#[test]
fn the_picture_sharpens_and_then_rests() {
    let mut h = host(drawing(0.9));
    assert!(h.is_tick_armed());
    h.widget.finish(vec![picture(1, 96, 96)]);
    fit(&mut h);
    let first = h.render();
    run(&mut h, 120.);
    let middle = h.render();
    let frames = run(&mut h, 4_000.);
    let last = h.render();
    assert!(frames < 80, "{frames} frames");
    assert!(!same_pixels(&first, &middle) && !same_pixels(&middle, &last));
    assert_still(&mut h);
    let mut still = reduced(done(1));
    assert_still(&mut still);
}

#[test]
fn variants_are_picked_by_pointer_and_arrows() {
    let mut h = host(done(4));
    run(&mut h, 2_000.);
    click_on(&mut h, "Picture 3 of 4");
    assert_eq!(h.widget.selected(), 2);
    assert_eq!(
        h.widget.take_event(),
        Some(ImageGenerationEvent::Selected(2))
    );
    keys(&mut h, &[Key::ArrowRight]);
    assert_eq!(h.widget.selected(), 3);
    keys(&mut h, &[Key::ArrowRight, Key::ArrowLeft, Key::ArrowLeft]);
    assert_eq!(h.widget.selected(), 1);
    while h.widget.take_event().is_some() {}
    click_on(&mut h, "Use this picture");
    assert_eq!(h.widget.take_event(), Some(ImageGenerationEvent::Use(1)));
    click_on(&mut h, "More like this");
    assert_eq!(
        h.widget.take_event(),
        Some(ImageGenerationEvent::MoreLike(1))
    );
}

#[test]
fn reduced_motion_shows_the_same_progress_without_frames() {
    let mut h = reduced(drawing(0.4));
    assert_still(&mut h);
    let a = h.render();
    h.widget.set_progress(0.8);
    assert!(!same_pixels(&a, &h.render()));
}

#[test]
fn stays_on_the_gpu_path_in_every_state() {
    assert_gpu(&mut host(drawing(0.4)));
    assert_gpu(&mut host(drawing(0.4).with_preview(picture(3, 16, 16))));
    let mut h = host(done(4));
    assert_gpu(&mut h);
    run(&mut h, 200.);
    assert_gpu(&mut h);
}

#[test]
fn odd_pictures_are_handled() {
    for (w, hgt) in [(1, 1), (1, 400), (400, 1), (0, 0)] {
        let mut g = drawing(0.4);
        g.finish(vec![picture(1, w, hgt)]);
        let mut h = host(g);
        h.render();
        run(&mut h, 300.);
        h.render();
    }
    let mut g = drawing(0.4);
    g.finish(vec![]);
    let mut h = host(g);
    assert!(
        find(&mut h, "No picture came back").is_some(),
        "{:?}",
        names(&mut h)
    );
}

#[test]
fn pictures_from_the_history_are_there_at_once() {
    let saved = ImageGeneration::new("A cat").with_pictures(vec![picture(9, 96, 96)]);
    assert_eq!(saved.state(), &ImageGenerationState::Done);
    let mut h = host(saved);
    assert!(!h.widget.wants_tick(), "nothing is left to reveal");
    let still = h.render().data;
    h.step_tick(400.);
    assert_eq!(still, h.render().data);
}

#[test]
fn a_screen_reader_hears_how_it_ended() {
    let mut h = host(drawing(0.4));
    let said = announced(&mut h, |h| h.widget.set_progress(0.6));
    assert!(said.is_empty(), "{said:?}");
    let said = announced(&mut h, |h| h.widget.finish(vec![picture(1, 8, 8); 2]));
    assert_eq!(said, ["2 pictures are ready"]);
    let failed = ImageGenerationState::Failed("Out of memory".into());
    let said = announced(&mut h, |h| h.widget.set_state(failed));
    assert_eq!(said, ["Out of memory"]);
}

#[test]
fn done_without_a_picture_offers_nothing_to_use() {
    let mut h = host(drawing(0.9));
    h.widget.set_state(ImageGenerationState::Done);
    fit(&mut h);
    assert!(matches!(h.widget.state(), ImageGenerationState::Failed(_)));
    assert!(find(&mut h, "Use this picture").is_none());
}

#[test]
fn enter_on_stop_does_not_take_the_picture_that_just_came() {
    let mut h = host(drawing(0.9));
    click_on(&mut h, "Stop");
    assert_eq!(h.widget.take_event(), Some(ImageGenerationEvent::Stop));
    h.widget.finish(vec![picture(1, 8, 8)]);
    fit(&mut h);
    keys(&mut h, &[Key::Enter]);
    assert_eq!(h.widget.take_event(), None);
    // Also when the focus only came by, without a press.
    let mut h = host(drawing(0.9));
    focus(&mut h);
    fit(&mut h);
    h.widget.finish(vec![picture(1, 8, 8)]);
    fit(&mut h);
    keys(&mut h, &[Key::Enter]);
    assert_eq!(h.widget.take_event(), None);
    keys(&mut h, &[Key::Tab, Key::Enter]);
    assert_eq!(h.widget.take_event(), Some(ImageGenerationEvent::Use(0)));
}
