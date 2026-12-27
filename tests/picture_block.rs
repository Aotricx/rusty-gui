//! Request identity, retry, assistive activation and fitted picture geometry.
#![allow(clippy::unwrap_used)]
#[path = "common/finger.rs"]
mod finger;
use rusty_gui::{
    platform::{headless::HeadlessHost, portable::TouchFeel},
    scene::ImageData,
    *,
};
use std::sync::Arc;
fn pixels() -> ImageState {
    ImageState::Ready(Arc::new(ImageData::from_solid(
        60,
        40,
        Theme::default_dark().palette.muted,
    )))
}
#[test]
fn only_the_current_request_can_finish_or_retry() {
    let mut picture = PictureBlock::new("plan", "Garden plan");
    let old = picture.token();
    let next = picture.set_source("plan", "Updated plan");
    assert!(!picture.set_state(old, pixels()));
    assert!(picture.set_state(next, ImageState::Retryable));
    let mut h = HeadlessHost::new(picture, Theme::default_light(), 320, 260, 2., false);
    h.click_on("Retry").unwrap();
    let retry = h.widget.token();
    assert_ne!(retry, next);
    assert_eq!(h.widget.take_action(), Some(PictureAction::Retry(retry)));
    assert!(!h.widget.set_state(next, pixels()));
    assert!(h.widget.set_state(retry, ImageState::Retryable));
    let button = h.accessibility_tree().find_by_name("Retry").unwrap().id;
    assert!(
        h.perform_accessibility_action(button, &AccessAction::Press)
            .handled
    );
    let pending = h.widget.token();
    h.widget.remove();
    assert!(!h.widget.set_state(pending, pixels()));
    assert_eq!(h.widget.take_action(), None);
    let mut other = PictureBlock::new("plan", "Garden plan");
    assert!(!other.set_state(old, pixels()));
}
#[test]
fn decoded_pictures_have_open_and_copy_without_upscaling() {
    let mut picture = PictureBlock::new("photo", "Orchard")
        .with_max_height(120.)
        .with_upscaling(false);
    let token = picture.token();
    assert!(picture.set_state(token, pixels()));
    let mut h = HeadlessHost::new(picture, Theme::default_dark(), 390, 320, 2., false);
    let visible = h.layout().children[0].content_bounds.unwrap();
    assert_eq!(visible.size(), Size::new(60., 40.));
    h.press_key(Key::Tab);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_action(), Some(PictureAction::Open(token)));
    let id = h.accessibility_tree().find_by_name("Copy").unwrap().id;
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert_eq!(h.widget.take_action(), Some(PictureAction::Copy(token)));
    let mut f = finger::Finger::new(h.widget, TouchFeel::Ios);
    let p = f
        .app
        .host
        .accessibility_tree()
        .find_by_name("Open")
        .unwrap()
        .bounds
        .center();
    f.tap(p.x, p.y);
    f.wait(8);
    assert_eq!(
        f.app.host.widget.take_action(),
        Some(PictureAction::Open(token))
    );
}
#[test]
fn loading_fallback_failure_and_pixels_fit_phone_and_desktop() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for alt in [
                "".to_owned(),
                "An illustrated map of the orchard. ".repeat(18),
            ] {
                let mut h = HeadlessHost::new(
                    PictureBlock::new("garden", &alt),
                    theme.clone(),
                    320,
                    640,
                    2.,
                    compact,
                );
                for state in [
                    None,
                    Some(ImageState::Unavailable),
                    Some(ImageState::Retryable),
                    Some(pixels()),
                ] {
                    if let Some(state) = state {
                        let token = h.widget.set_source("garden", &alt);
                        assert!(h.widget.set_state(token, state));
                    }
                    assert!(h.audit().is_empty(), "{:?}", h.audit());
                    assert!(
                        h.accessibility_tree()
                            .find_by_name(if alt.is_empty() { "Picture" } else { &alt })
                            .is_some()
                    );
                }
            }
        }
    }
}

#[test]
fn a_note_routes_replies_to_unchanged_image_spans_only() {
    let mut note = LiveNote::new(SourceBlocks::parse("one\n\n![Map](map.png)"));
    let picture = PictureBlock::new("photo", "Map");
    let token = picture.token();
    assert!(note.attach_picture(5, picture));
    let mut h = HeadlessHost::new(note, Theme::default_dark(), 390, 540, 2., true);
    let edit = h.widget.document().plan(0..3, "longer").unwrap();
    assert!(h.widget.apply_edit(edit));
    assert_eq!(h.widget.picture_key(token), Some("photo"));
    assert!(h.widget.set_picture_state(token, pixels()));
    h.click_on("Open").unwrap();
    assert_eq!(
        h.widget.take_picture_action(),
        Some(PictureAction::Open(token))
    );
    // Typing after moving focus to an image must never edit the old paragraph.
    h.type_text("x");
    assert_eq!(h.widget.source(), "longer\n\n![Map](map.png)");
    let next = PictureBlock::new("photo", "Map");
    let token = next.token();
    assert!(h.widget.attach_picture(8, next));
    let edit = h
        .widget
        .document()
        .plan(8..h.widget.source().len(), "")
        .unwrap();
    assert!(h.widget.apply_edit(edit));
    assert_eq!(h.widget.picture_key(token), None);
    assert!(!h.widget.set_picture_state(token, pixels()));
    assert!(h.audit().is_empty(), "{:?}", h.audit());
}
