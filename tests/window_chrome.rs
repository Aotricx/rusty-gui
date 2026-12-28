//! Window chrome configuration, runtime setters through `WindowHandle`, and the `TitleBar`
//! widget that draws a custom title bar and window controls.
use rusty_gui::platform::chrome::{
    ControlsSide, ControlsStyle, WindowChrome, WindowControl, WindowUpdates,
};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::window::WindowSettings;

fn find(node: &LayoutNode, name: &str) -> Option<Rect> {
    if node.label == name {
        Some(node.bounds)
    } else {
        node.children.iter().find_map(|n| find(n, name))
    }
}
fn down(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn up(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn chrome_defaults_are_the_native_title_bar() {
    let c = WindowChrome::default();
    assert!(!c.is_custom());
    assert_eq!(c.title_bar_height, 0.);
    assert!(c.show_title);
    assert_eq!(c.controls_style, ControlsStyle::Native);
    assert_eq!(c.title_bar_color, None);
    // The platform default side: left on macOS, right elsewhere.
    assert_eq!(
        c.controls_side,
        if cfg!(target_os = "macos") {
            ControlsSide::Left
        } else {
            ControlsSide::Right
        }
    );
}

#[test]
fn chrome_builders_sanitize_height_and_expose_geometry() {
    for bad in [-4., f32::NAN, f32::INFINITY] {
        assert_eq!(WindowChrome::custom(bad).title_bar_height, 0.);
    }
    let c = WindowChrome::custom(40.).with_controls_side(ControlsSide::Right);
    assert!(c.is_custom());
    assert_eq!(c.title_bar_rect(800.), Rect::new(0., 0., 800., 40.));
    assert_eq!(WindowChrome::default().title_bar_rect(800.), Rect::ZERO);
    let controls = c
        .with_controls_style(ControlsStyle::Circles)
        .controls_rect(800.);
    assert_eq!(controls.right(), 800.);
    assert_eq!(controls.height, 40.);
    let left = WindowChrome::custom(40.)
        .with_controls_side(ControlsSide::Left)
        .with_controls_style(ControlsStyle::Circles)
        .controls_rect(800.);
    assert_eq!(left.x, 0.);
    assert_eq!(left.width, controls.width);
    let hidden = WindowChrome::custom(40.).with_controls_style(ControlsStyle::Hidden);
    assert_eq!(hidden.controls_rect(800.).width, 0.);
    assert_eq!(hidden.reserved_width(), 0.);
    // Glyph controls are three 46px caption buttons.
    let glyphs = WindowChrome::custom(40.).with_controls_style(ControlsStyle::Glyphs);
    assert_eq!(glyphs.reserved_width(), 138.);
}

#[test]
fn window_config_and_settings_carry_chrome() {
    let chrome = WindowChrome::custom(36.)
        .with_title_bar_color(Some(Color::rgb(10, 20, 30)))
        .with_show_title(false);
    let config =
        WindowConfig::desktop("Chrome", 400, 300, Theme::default_dark()).with_chrome(chrome);
    assert_eq!(config.chrome, chrome);
    let settings = WindowSettings::from(config);
    assert_eq!(settings.chrome, chrome);
    assert_eq!(WindowSettings::default().chrome, WindowChrome::default());
}

#[test]
fn handle_setters_apply_on_the_ui_thread_and_coalesce() {
    let handle = WindowHandle::new();
    assert_eq!(handle.title(), None);
    assert!(handle.set_title("First"));
    assert!(handle.set_title("Second"));
    let chrome = WindowChrome::custom(32.);
    assert!(handle.set_chrome(chrome));
    assert_eq!(handle.title().as_deref(), Some("Second"));
    assert_eq!(handle.chrome(), Some(chrome));
    assert!(handle.request_control(WindowControl::Minimize));
    assert!(handle.request_control(WindowControl::ToggleMaximize));
    let updates = handle.take_updates();
    assert_eq!(
        updates,
        WindowUpdates {
            title: Some("Second".into()),
            chrome: Some(chrome),
            controls: vec![WindowControl::Minimize, WindowControl::ToggleMaximize],
        }
    );
    assert!(handle.take_updates().is_empty());
    // Interior NULs would truncate a native title.
    handle.set_title("a\0b");
    assert_eq!(handle.take_updates().title.as_deref(), Some("ab"));
    handle.close();
    assert!(!handle.set_title("late"));
    assert!(!handle.set_chrome(chrome));
    assert!(!handle.request_control(WindowControl::Close));
}

#[test]
fn headless_host_applies_updates_when_it_pumps_wakes() {
    let mut host = HeadlessHost::new(Button::new("x"), Theme::default_dark(), 200, 100, 1., false);
    assert_eq!(host.title(), None);
    let handle = host.handle();
    handle.set_title("Live title");
    handle.set_chrome(WindowChrome::custom(30.));
    handle.request_control(WindowControl::Close);
    let response = host.pump_wakes();
    assert!(response.is_some_and(|r| r.needs_repaint));
    assert_eq!(host.title().as_deref(), Some("Live title"));
    assert_eq!(host.chrome(), WindowChrome::custom(30.));
    assert_eq!(host.take_control_requests(), vec![WindowControl::Close]);
    assert!(host.take_control_requests().is_empty());
    assert!(host.pump_wakes().is_none());
}

fn bar(chrome: WindowChrome, handle: &WindowHandle) -> HeadlessHost<TitleBar> {
    let widget = TitleBar::new("Symbiotes", chrome, handle.clone());
    let mut host = HeadlessHost::new(widget, Theme::default_dark(), 480, 160, 2., false);
    host.padding = Insets::all(0.);
    host.layout();
    host
}

#[test]
fn title_bar_buttons_request_window_controls() {
    for style in [ControlsStyle::Circles, ControlsStyle::Glyphs] {
        for side in [ControlsSide::Left, ControlsSide::Right] {
            let handle = WindowHandle::new();
            let chrome = WindowChrome::custom(40.)
                .with_controls_style(style)
                .with_controls_side(side);
            let mut host = bar(chrome, &handle);
            let node = host.layout();
            let close = find(&node, "Close window").unwrap_or_default();
            let min = find(&node, "Minimize window").unwrap_or_default();
            let max = find(&node, "Maximize window").unwrap_or_default();
            assert!(close.width > 0. && min.width > 0. && max.width > 0.);
            // Controls stay on the configured side and clear of the title.
            let region = chrome.controls_rect(480.);
            for r in [close, min, max] {
                assert!(region.contains_half_open(r.center()), "{style:?} {side:?}");
            }
            for (rect, control) in [
                (close, WindowControl::Close),
                (min, WindowControl::Minimize),
                (max, WindowControl::ToggleMaximize),
            ] {
                host.dispatch(&down(rect.center()));
                host.dispatch(&up(rect.center()));
                assert_eq!(handle.take_updates().controls, vec![control]);
            }
            // Press and release on different targets does not activate.
            host.dispatch(&down(close.center()));
            host.dispatch(&up(min.center()));
            assert!(handle.take_updates().controls.is_empty());
        }
    }
}

#[test]
fn the_sign_of_a_round_button_stays_inside_its_circle() {
    let handle = WindowHandle::new();
    let chrome = WindowChrome::custom(40.).with_controls_style(ControlsStyle::Circles);
    let mut host = bar(chrome, &handle);
    let node = host.layout();
    for name in ["Close window", "Minimize window", "Maximize window"] {
        let center = find(&node, name).unwrap_or_default().center();
        let at = |shot: &rusty_gui::Pixmap, x: f32, y: f32| {
            shot.pixel(((center.x + x) * 2.) as u32, ((center.y + y) * 2.) as u32)
        };
        host.dispatch(&Event::PointerMove(Point::new(400., 100.)));
        let rest = host.render();
        host.dispatch(&Event::PointerMove(center));
        let hot = host.render();
        for corner in [(-5., -5.), (5., -5.), (-5., 5.), (4.9, 4.9)] {
            let (x, y) = corner;
            assert_eq!(at(&hot, x, y), at(&rest, x, y), "{name} {corner:?}");
        }
        // Its color shows on both sides of the sign.
        assert_eq!(at(&hot, -4.9, 0.), at(&hot, 4.5, 0.), "{name}");
        assert_ne!(at(&hot, -4.9, 0.), at(&rest, -4.9, 0.), "{name}");
    }
}

#[test]
fn title_bar_edges_are_half_open_and_empty_band_is_left_for_dragging() {
    let handle = WindowHandle::new();
    let chrome = WindowChrome::custom(40.)
        .with_controls_style(ControlsStyle::Glyphs)
        .with_controls_side(ControlsSide::Right);
    let mut host = bar(chrome, &handle);
    let node = host.layout();
    let close = find(&node, "Close window").unwrap_or_default();
    let min = find(&node, "Minimize window").unwrap_or_default();
    // The shared edge belongs to the next button, never to both.
    let edge = Point::new(min.right(), min.center().y);
    host.dispatch(&down(edge));
    host.dispatch(&up(edge));
    let got = handle.take_updates().controls;
    assert_eq!(got.len(), 1);
    assert_ne!(got[0], WindowControl::Minimize);
    let _ = close;
    // A press on empty band is not handled, so the native host starts a window drag.
    let empty = Point::new(240., 20.);
    assert!(!host.dispatch(&down(empty)).handled);
    // Below the band is not the title bar at all.
    assert!(!host.dispatch(&down(Point::new(10., 100.))).handled);
    // Double-clicking the band toggles maximize.
    host.dispatch(&Event::MultiClick {
        pos: empty,
        button: MouseButton::Left,
        count: 2,
        modifiers: Modifiers::default(),
    });
    assert_eq!(
        handle.take_updates().controls,
        vec![WindowControl::ToggleMaximize]
    );
}

#[test]
fn title_bar_keyboard_focus_and_activation() {
    let handle = WindowHandle::new();
    let chrome = WindowChrome::custom(40.).with_controls_style(ControlsStyle::Glyphs);
    let mut host = bar(chrome, &handle);
    let key = |key| Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    };
    // Not focused: keys are ignored.
    assert!(!host.dispatch(&key(Key::Enter)).handled);
    host.focused = Some(host.widget.id());
    assert!(host.dispatch(&key(Key::Tab)).handled); // minimize
    assert!(host.dispatch(&key(Key::Tab)).handled); // maximize
    host.dispatch(&key(Key::Enter));
    assert_eq!(
        handle.take_updates().controls,
        vec![WindowControl::ToggleMaximize]
    );
    assert!(host.dispatch(&key(Key::ArrowLeft)).handled);
    host.dispatch(&key(Key::Character(' ')));
    assert_eq!(
        handle.take_updates().controls,
        vec![WindowControl::Minimize]
    );
    host.dispatch(&key(Key::Tab));
    host.dispatch(&key(Key::Tab)); // close
    let leave = host.dispatch(&key(Key::Tab));
    assert!(
        !leave.handled && leave.release_focus,
        "Tab leaves after the last control"
    );
}

#[test]
fn hidden_controls_draw_nothing_and_title_can_be_hidden() {
    let handle = WindowHandle::new();
    let chrome = WindowChrome::custom(40.)
        .with_controls_style(ControlsStyle::Hidden)
        .with_show_title(false);
    let mut host = bar(chrome, &handle);
    let node = host.layout();
    assert!(find(&node, "Close window").is_none());
    assert!(find(&node, "Title").is_none());
    let plain = bar(WindowChrome::custom(40.), &handle).layout();
    assert!(find(&plain, "Title").is_some());
}

#[test]
fn title_bar_four_mode_audit_and_colour() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for style in [ControlsStyle::Circles, ControlsStyle::Glyphs] {
                for side in [ControlsSide::Left, ControlsSide::Right] {
                    let handle = WindowHandle::new();
                    let chrome = WindowChrome::custom(if compact { 48. } else { 40. })
                        .with_controls_style(style)
                        .with_controls_side(side);
                    let widget = TitleBar::new("Symbiotes", chrome, handle);
                    let mut host = HeadlessHost::new(widget, theme.clone(), 480, 120, 2., compact);
                    host.padding = Insets::all(0.);
                    let findings = host.audit();
                    assert!(
                        findings.is_empty(),
                        "{:?} {compact} {style:?} {side:?}: {findings:?}",
                        theme.mode
                    );
                }
            }
        }
    }
    // A custom title bar colour is painted into the band, and ink is chosen to stay readable.
    let handle = WindowHandle::new();
    let tint = Color::rgb(200, 40, 60);
    let chrome = WindowChrome::custom(40.).with_title_bar_color(Some(tint));
    let mut host = bar(chrome, &handle);
    let shot = host.render();
    assert_eq!(shot.pixel(40, 40), tint);
    assert!(host.audit().is_empty());
}

#[test]
fn title_bar_ids_survive_a_relayout() {
    let handle = WindowHandle::new();
    let chrome = WindowChrome::custom(40.).with_controls_style(ControlsStyle::Glyphs);
    let mut host = bar(chrome, &handle);
    let ids = |node: LayoutNode| node.children.iter().map(|n| n.id).collect::<Vec<_>>();
    let first = ids(host.layout());
    assert_eq!(first.len(), 4);
    assert_eq!(ids(host.layout()), first);
}

#[test]
fn a_linux_window_shows_the_way_back_and_keeps_close_at_the_corner() {
    let names = |host: &mut HeadlessHost<TitleBar>| {
        let mut found: Vec<(f32, String)> = host.layout().children[1..]
            .iter()
            .map(|n| (n.bounds.x, n.label.to_string()))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.into_iter().map(|(_, name)| name).collect::<Vec<_>>()
    };
    let handle = WindowHandle::new();
    let right = WindowChrome::custom(44.)
        .with_controls_style(ControlsStyle::Glyphs)
        .with_controls_side(ControlsSide::Right)
        .with_desktop_habits(true);
    let mut host = bar(right, &handle);
    let usual = ["Minimize window", "Maximize window", "Close window"];
    assert_eq!(names(&mut host), usual);
    let sign = |host: &mut HeadlessHost<TitleBar>| {
        let at = find(&host.layout(), "Minimize window").unwrap_or_default();
        let shot = host.render();
        // Of the button in the middle.
        let (x, y) = (at.right() as i32, at.y as i32);
        (0..46 * 44)
            .map(|i| Point::new((x + i % 46) as f32 + 0.5, (y + i / 46) as f32 + 0.5))
            .map(|p| shot.read_logical(p))
            .collect::<Vec<_>>()
    };
    let one = sign(&mut host);
    handle.set_maximized(true);
    assert_eq!(names(&mut host)[1], "Restore window");
    assert!(sign(&mut host) != one, "the symbol shows the way back");
    assert!(host.audit().is_empty());
    // Everywhere else the button keeps its name and its look.
    let mut other = bar(right.with_desktop_habits(false), &handle);
    assert_eq!(names(&mut other), usual);
    handle.set_maximized(false);
    assert_eq!(names(&mut host), usual);
    let mut left = bar(right.with_controls_side(ControlsSide::Left), &handle);
    assert_eq!(
        names(&mut left),
        ["Close window", "Minimize window", "Maximize window"]
    );
}

/// On Windows the symbols were about twice as big as those of every other window, and at 125 and 150
/// percent their lines lay between two pixels.
#[test]
fn the_symbols_of_windows_are_small_and_sharp_at_every_scale() {
    let handle = WindowHandle::new();
    let chrome = WindowChrome::custom(44.)
        .with_controls_style(ControlsStyle::Glyphs)
        .with_controls_side(ControlsSide::Right)
        .with_desktop_habits(true)
        .with_fine_glyphs(true);
    for (scale, size, line) in [(1., 10, 1), (1.25, 13, 1), (1.5, 15, 2), (2., 20, 2)] {
        for (name, maximized) in [
            ("Minimize window", false),
            ("Maximize window", false),
            ("Restore window", true),
            ("Close window", false),
        ] {
            handle.set_maximized(maximized);
            let bar = TitleBar::new("", chrome, handle.clone());
            let mut host = HeadlessHost::new(bar, Theme::default_dark(), 480, 160, scale, false);
            host.padding = Insets::all(0.);
            let button = find(&host.layout(), name).unwrap_or_default();
            let shot = host.render();
            let px = |v: f32| (v * scale) as u32;
            let empty = shot.pixel(px(button.x) + 3, px(button.y) + 3);
            let drawn: Vec<_> = (px(button.x) + 3..px(button.right()) - 3)
                .flat_map(|x| (px(button.y) + 3..px(button.bottom()) - 3).map(move |y| (x, y)))
                .map(|(x, y)| (x, y, shot.pixel(x, y)))
                .filter(|(.., ink)| *ink != empty)
                .collect();
            let span = |of: fn(&(u32, u32, Color)) -> u32| {
                let all = || drawn.iter().map(of);
                all().max().unwrap_or(0) + 1 - all().min().unwrap_or(0)
            };
            let height = if name.starts_with("Min") { line } else { size };
            let found = (span(|p| p.0), span(|p| p.1));
            assert_eq!(found, (size, height), "{name} at {scale}");
            if name != "Close window" {
                let ink = drawn[0].2;
                let sharp = drawn.iter().all(|p| p.2 == ink);
                assert!(sharp, "{name} at {scale} has no pixel in between");
            }
            if name == "Maximize window" {
                let edges = size * size - (size - 2 * line) * (size - 2 * line);
                assert_eq!(drawn.len(), edges as usize, "the line of {name} at {scale}");
            }
        }
    }
    // Everywhere else they stay as they were.
    assert_eq!(WindowChrome::default().fine_glyphs, cfg!(windows));
}
