//! File preview fit, zoom, navigation and accessible metadata.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{image::ImageData, markdown::Language, platform::headless::HeadlessHost, *};
use std::sync::Arc;

fn image() -> FileContent {
    FileContent::Image(Arc::new(ImageData::from_solid(
        480,
        240,
        Theme::default_dark().palette.accent,
    )))
}

fn mount(content: FileContent) -> HeadlessHost<FilePreview> {
    let w = FilePreview::new("Document", "Today", content);
    let mut h =
        HeadlessHost::new(w, Theme::default_light(), 320, 240, 2., true).with_padding(Insets::ZERO);
    h.focused = Some(h.widget.id());
    h.layout();
    h
}

fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}

fn pointer(pos: Point, down: bool) -> Event {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    if down {
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    }
}

fn locate<'a>(n: &'a LayoutNode, label: &str) -> Option<&'a LayoutNode> {
    if n.label == label {
        Some(n)
    } else {
        n.children.iter().find_map(|c| locate(c, label))
    }
}

#[test]
fn preview_fits_long_names_and_every_supported_content() {
    let name = "Long name with emoji 🌿 and accent e\u{301} ".repeat(8);
    let detail = "November 12, 2026 · 32.6 MB";
    for mut theme in [Theme::default_light(), Theme::default_dark()] {
        for d in [Density::Comfortable, Density::Compact] {
            theme.spacing = Spacing::for_density(d);
            for (compact, width, height) in [
                (true, 260, 240),
                (true, 320, 480),
                (true, 390, 560),
                (false, 260, 240),
                (false, 1050, 560),
            ] {
                for content in [
                    image(),
                    FileContent::Text("Wide body with punctuation. ".repeat(12)),
                    FileContent::Markdown(
                        "# Record\n\n- [ ] Review\n\n[Map](https://example.com)".into(),
                    ),
                    FileContent::Code(Language::Rust, "fn main() {}\n".repeat(15)),
                    FileContent::Unknown,
                    FileContent::Text(String::new()),
                ] {
                    let w = FilePreview::new(&name, detail, content);
                    let mut h = HeadlessHost::new(w, theme.clone(), width, height, 2., compact)
                        .with_padding(Insets::ZERO);
                    let findings = h.audit();
                    assert!(findings.is_empty(), "{width} {compact} {findings:#?}");
                    let root = h.layout();
                    let sem = root.semantics.unwrap();
                    assert_eq!(sem.name.as_deref(), Some(name.as_str()));
                    assert!(sem.description.unwrap().contains(detail));
                }
            }
        }
    }
}

#[test]
fn image_buttons_shortcuts_gestures_and_navigation() {
    let mut h = mount(image());
    let n = h.layout();
    let plus = locate(&n, "Zoom in").unwrap().bounds;
    let fit = locate(&n, "Fit image").unwrap();
    let minus = locate(&n, "Zoom out").unwrap().bounds;
    assert!(
        plus.x - fit.bounds.right() >= h.theme.spacing.touch_gap
            && fit.bounds.x - minus.right() >= h.theme.spacing.touch_gap
    );
    assert!(h.dispatch(&pointer(plus.center(), true)).needs_repaint);
    h.dispatch(&pointer(Point::new(plus.x - 1., plus.center().y), false));
    assert_eq!(h.widget.image_zoom(), Some(1.));
    h.dispatch(&pointer(plus.center(), true));
    h.dispatch(&pointer(plus.center(), false));
    assert!(h.widget.image_zoom().unwrap() > 1.);
    h.layout();
    assert!(
        h.perform_accessibility_action(fit.id, &AccessAction::Press)
            .handled
    );
    assert_eq!(h.widget.image_zoom(), Some(1.));
    h.dispatch(&key(Key::Character('+')));
    h.dispatch(&key(Key::Character('+')));
    assert!(h.dispatch(&key(Key::ArrowRight)).handled);
    assert!(h.widget.scroll_offset().x > 0.);
    assert!(h.dispatch(&key(Key::Character('0'))).handled);
    assert_eq!(h.widget.scroll_offset(), Point::ZERO);
    let pos = Point::new(145., 110.);
    assert!(h.dispatch(&Event::Magnify { pos, delta: 1. }).handled);
    assert_eq!(h.widget.image_zoom(), Some(2.));
    let before = h.widget.scroll_offset().x;
    h.dispatch(&pointer(pos, true));
    h.dispatch(&Event::PointerMove(Point::new(128., 110.)));
    h.dispatch(&pointer(Point::new(128., 110.), false));
    assert!(h.widget.scroll_offset().x > before);
    h.dispatch(&Event::SmartMagnify { pos });
    assert_eq!(h.widget.image_zoom(), Some(1.));
    assert!(!h.is_tick_armed());
}

#[test]
fn real_documents_scroll_and_finish_at_the_start() {
    for content in [
        FileContent::Text("One\nTwo\nThree\n".repeat(18)),
        FileContent::Markdown("## Notes\n\nFirst paragraph.\n\n".repeat(15)),
        FileContent::Code(Language::Python, "print('sample')\n".repeat(30)),
    ] {
        let mut h = mount(content);
        assert!(h.dispatch(&key(Key::PageDown)).handled);
        assert!(h.widget.scroll_offset().y > 0.);
        h.dispatch(&key(Key::Home));
        assert_eq!(h.widget.scroll_offset(), Point::ZERO);
        h.dispatch(&Event::Scroll {
            pos: Point::new(80., 135.),
            delta_x: 0.,
            delta_y: 36.,
            modifiers: Modifiers::default(),
        });
        assert!(h.widget.scroll_offset().y > 0.);
        assert!(h.audit().is_empty());
    }
}

#[test]
fn links_are_forwarded_without_opening_an_external_target() {
    let mut h = mount(FileContent::Markdown("[Read](https://example.com)".into()));
    h.dispatch(&key(Key::Tab));
    h.dispatch(&key(Key::Enter));
    assert_eq!(
        h.widget.take_activated_link().as_deref(),
        Some("https://example.com")
    );
    assert!(h.widget.take_activated_link().is_none());
}

#[test]
fn wrapped_text_stays_clear_of_the_scrollbar_target() {
    let mut h = mount(FileContent::Text(
        "The stream follows the ridge. ".repeat(30),
    ));
    let tree = h.layout();
    let viewport = locate(&tree, "Scrollable").unwrap().bounds;
    let text = locate(&tree, "Selectable text").unwrap().bounds;
    assert!(viewport.right() - text.right() >= h.theme.control_heights.touch);
}

#[test]
fn actual_pixels_hold_the_anchor_until_an_edge_and_drag_does_not_toggle() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let pixels = Arc::new(ImageData::from_solid(800, 1600, theme.palette.text));
            let mut h = HeadlessHost::new(
                ImageViewport::new(pixels).with_alt("Portrait"),
                theme.clone(),
                320,
                400,
                2.,
                compact,
            )
            .with_padding(Insets::ZERO);
            assert!(h.audit().is_empty());
            assert_eq!(
                h.layout().semantics.unwrap().name.as_deref(),
                Some("Portrait")
            );
            let p = Point::new(180., 220.);
            h.dispatch(&pointer(p, true));
            h.dispatch(&pointer(p, false));
            assert_eq!(h.widget.image_bounds().width, 400.);
            assert_eq!(h.widget.offset(), Point::new(20., 20.));
            h.dispatch(&pointer(p, true));
            h.dispatch(&Event::PointerMove(Point::new(100., 110.)));
            h.dispatch(&pointer(Point::new(100., 110.), false));
            assert_eq!(h.widget.zoom(), 2.);
            h.scale_factor = 1.;
            h.width = 900;
            h.layout();
            assert_eq!(h.widget.image_bounds().width, 800.);
            assert_eq!(h.widget.offset().x, 0.);
            h.press_key(Key::Character('0'));
            assert_eq!(h.widget.zoom(), 1.);
            h.perform_accessibility_action(h.widget.id(), &AccessAction::Press);
            assert_eq!(h.widget.image_bounds().height, 1600.);
            let mut finger = hand::Hand {
                host: h,
                at: Point::ZERO,
                now: 1000,
            };
            finger.tap(Point::new(450., 200.));
            assert_eq!(finger.host.widget.zoom(), 1.);
            let mut small = HeadlessHost::new(
                ImageViewport::new(Arc::new(ImageData::from_solid(40, 60, theme.palette.text))),
                theme.clone(),
                320,
                400,
                2.,
                compact,
            );
            small.layout();
            assert_eq!(small.widget.mode(), ImageMode::ScaleDown);
            assert_eq!(small.widget.image_bounds().width, 20.);
            assert!(small.widget.set_mode(ImageMode::Fit));
            assert!(small.widget.image_bounds().width > 20.);
            assert!(small.widget.set_mode(ImageMode::Factor(0.5)));
            assert_eq!(small.widget.zoom(), 0.5);
            assert!(!small.widget.set_mode(ImageMode::Factor(f32::NAN)));
            assert_eq!(small.widget.mode(), ImageMode::Factor(0.5));
            small.widget.fit();
            assert_eq!(small.widget.image_bounds().width, 20.);
            let mut other = mount(FileContent::Image(Arc::new(ImageData::from_solid(
                40,
                60,
                theme.palette.text,
            ))));
            assert!(other.widget.set_image_mode(ImageMode::ScaleDown));
            assert_eq!(other.widget.image_rect().unwrap().width, 20.);
        }
    }
}

#[test]
fn actual_pixels_follow_the_display_while_fit_and_custom_steps_follow_the_frame() {
    for (width, height) in [(40, 20), (1600, 800)] {
        let mut h = mount(FileContent::Image(Arc::new(ImageData::from_solid(
            width,
            height,
            Theme::default_dark().palette.info,
        ))));
        let fitted = h.widget.image_rect().unwrap();
        let actual = locate(&h.layout(), "Actual pixels").unwrap().id;
        assert!(
            h.perform_accessibility_action(actual, &AccessAction::Press)
                .handled
        );
        assert_eq!(h.widget.image_mode(), Some(ImageMode::ActualPixels));
        let one = h.widget.image_rect().unwrap();
        assert_eq!(one.width, width as f32 / 2.);
        assert_eq!(one.height, height as f32 / 2.);
        assert_eq!(h.widget.image_zoom().unwrap() < 1., width == 40);
        h.width = 390;
        h.layout();
        assert_eq!(h.widget.image_rect().unwrap().width, one.width);
        h.scale_factor = 1.;
        h.layout();
        assert_eq!(h.widget.image_rect().unwrap().width, width as f32);
        h.dispatch(&key(Key::ArrowRight));
        assert!(h.widget.set_image_mode(ImageMode::Fit));
        assert_eq!(h.widget.scroll_offset(), Point::ZERO);
        assert!(h.widget.set_image_mode(ImageMode::Factor(0.5)));
        assert_eq!(h.widget.image_zoom(), Some(0.5));
        assert!(!h.widget.set_image_mode(ImageMode::Factor(f32::NAN)));
        h.dispatch(&key(Key::Character('0')));
        assert_eq!(h.widget.image_mode(), Some(ImageMode::Fit));
        assert!(h.widget.image_rect().unwrap().width >= fitted.width);
        assert!(h.audit().is_empty());
    }
    let mut other = mount(FileContent::Text(String::new()));
    assert!(!other.widget.set_image_mode(ImageMode::ActualPixels));
    assert!(other.widget.image_mode().is_none());
    assert!(other.widget.image_rect().is_none());
}

#[test]
fn touch_and_keyboard_share_zoom_stops_and_resizing_clamps_a_pan() {
    use rusty_gui::input::{PointerInfo, PointerKind};
    let mut h = mount(image());
    h.widget = h.widget.with_image_steps([2., 0.25, 0., 2., f32::NAN, 3.]);
    let minus = locate(&h.layout(), "Zoom out").unwrap().bounds.center();
    for down in [true, false] {
        h.dispatch_pointer(
            &pointer(minus, down),
            PointerInfo::new(if down { 1 } else { 2 }, PointerKind::Touch),
        );
    }
    assert_eq!(h.widget.image_zoom(), Some(0.25));
    for step in [1., 2., 3., 3.] {
        h.dispatch(&key(Key::Character('+')));
        assert_eq!(h.widget.image_zoom(), Some(step));
    }
    h.dispatch(&key(Key::ArrowRight));
    assert!(h.widget.scroll_offset().x > 0.);
    h.width = 1600;
    h.layout();
    assert_eq!(h.widget.scroll_offset().x, 0.);
    h.dispatch(&key(Key::Character('1')));
    assert_eq!(h.widget.image_mode(), Some(ImageMode::ActualPixels));
}
