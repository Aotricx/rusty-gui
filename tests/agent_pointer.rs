//! Desktop coordinates, click feedback and compositing.
use rusty_gui::{platform::headless::HeadlessHost, scene::ImageData, *};
use std::sync::Arc;

#[test]
fn pointer_is_passive_reversible_and_settles() {
    let mut h = HeadlessHost::new(
        AgentPointer::new("Nova"),
        Theme::default_dark(),
        480,
        340,
        2.,
        false,
    );
    let origin = Point::new(0., 0.);
    h.widget.set_position(origin);
    assert!(h.widget.move_to(Point::new(1., 1.), &h.theme).request_tick);
    assert!(!h.dispatch(&Event::PointerMove(origin)).handled);
    assert!(h.dispatch(&Event::Tick { dt_ms: 60. }).request_tick);
    let mid = h.widget.position();
    assert!(mid.x > 0. && mid.x < 1.);
    assert!(h.widget.move_to(origin, &h.theme).request_tick);
    assert_eq!(h.widget.position(), mid);
    assert!(!h.dispatch(&Event::Tick { dt_ms: 240. }).request_tick);
    assert_eq!(h.widget.position(), origin);
    assert!(h.widget.click(&h.theme).request_tick);
    h.theme.motion.reduced = true;
    assert!(!h.dispatch(&Event::PointerMove(origin)).request_tick);
    assert!(!h.widget.move_to(Point::new(2., -1.), &h.theme).request_tick);
    assert_eq!(h.widget.position(), Point::new(1., 0.));
    assert!(!h.widget.click(&h.theme).request_tick);
}

#[test]
fn long_pointer_names_flip_inside_every_corner() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for density in [Density::Compact, Density::Comfortable] {
            for (compact, width) in [(true, 320), (true, 390), (false, 960)] {
                let theme = ThemeSelection {
                    mode,
                    density,
                    ..Default::default()
                }
                .build_theme();
                let mut h = HeadlessHost::new(
                    AgentPointer::new(
                        "An unusually long name for a computer assistant with a pointer",
                    ),
                    theme,
                    width,
                    320,
                    2.,
                    compact,
                );
                for style in [PointerStyle::Bot, PointerStyle::Arrow, PointerStyle::Laser] {
                    h.widget.set_style(style);
                    for x in [0., 0.5, 1.] {
                        for y in [0., 0.5, 1.] {
                            h.widget.set_position(Point::new(x, y));
                            let tree = h.layout();
                            let badge = h.widget.label_bounds(&h.theme);
                            assert!(
                                badge.width > 0.
                                    && badge.x >= tree.bounds.x
                                    && badge.right() <= tree.bounds.right() + 0.001
                            );
                            assert!(
                                badge.y >= tree.bounds.y
                                    && badge.bottom() <= tree.bounds.bottom() + 0.001
                            );
                            assert!(h.audit().is_empty());
                        }
                    }
                    h.record_scene();
                }
            }
        }
    }
}

fn mouse(pos: Point, down: bool) -> Event {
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

#[test]
fn letterbox_clicks_cancel_outside_and_keyboard_matches_pointer() {
    let mut view = DesktopView::new("Test screen", AgentPointer::new("Nova"));
    view.set_frame(Some(Arc::new(ImageData::from_solid(
        400,
        200,
        Theme::default_light().palette.surface,
    ))));
    let mut h = HeadlessHost::new(view, Theme::default_dark(), 400, 400, 2., false)
        .with_padding(Insets::ZERO);
    h.layout();
    let center = Point::new(200., 200.);
    assert!(!h.dispatch(&mouse(center, true)).handled);
    h.widget.set_interactive(true);
    h.layout();
    let blank = Point::new(100., 20.);
    assert!(!h.dispatch(&mouse(blank, true)).handled);
    assert!(h.dispatch(&mouse(center, true)).handled);
    h.dispatch(&mouse(blank, false));
    assert_eq!(h.widget.take_click(), None);
    h.dispatch(&mouse(center, true));
    h.dispatch(&mouse(center, false));
    assert_eq!(h.widget.take_click(), Some(Point::new(0.5, 0.5)));
    assert_eq!(h.widget.take_click(), None);
    for key in [Key::ArrowLeft, Key::Enter] {
        assert!(
            h.dispatch(&Event::KeyDown {
                keypad: false,
                key,
                modifiers: Modifiers::default()
            })
            .handled
        );
    }
    let key_click = h.widget.take_click().unwrap();
    assert!(key_click.x < 0.5 && key_click.y == 0.5);
    assert!(h.audit().is_empty());
    h.dispatch(&mouse(center, true));
    h.widget.set_interactive(false);
    h.dispatch(&mouse(center, false));
    assert_eq!(h.widget.take_click(), None);
}
