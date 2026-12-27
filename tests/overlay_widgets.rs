//! Behavioral, layout and render coverage for the overlay controls.
use rusty_gui::{
    diff::{DiffModel, DiffOptions},
    syntax::Lang,
    widgets::{date_picker::*, dialog::*, menu::*, tooltip::*},
    *,
};
use std::{cell::RefCell, rc::Rc};

fn context(theme: &Theme, compact: bool) -> UiContext<'_> {
    UiContext {
        theme,
        focused: None,
        scale_factor: 2.,
        compact,
        focus_visible: true,
    }
}
fn viewport(compact: bool) -> Rect {
    Rect::new(0., 0., if compact { 390. } else { 1100. }, 800.)
}
fn find(node: &LayoutNode, name: &str) -> Option<Rect> {
    if node.label == name {
        Some(node.bounds)
    } else {
        node.children.iter().find_map(|n| find(n, name))
    }
}
fn rect(node: &LayoutNode, name: &str) -> Rect {
    find(node, name).unwrap_or_else(|| panic!("Missing {name}"))
}
fn key(w: &mut impl Widget, k: Key, c: &UiContext<'_>) -> EventResponse {
    w.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: k,
            modifiers: Modifiers::default(),
        },
        c,
    )
}
fn down(w: &mut impl Widget, p: Point, c: &UiContext<'_>) -> EventResponse {
    w.handle_event(
        &Event::PointerDown {
            pos: p,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        c,
    )
}
fn click(w: &mut impl Widget, r: Rect, c: &UiContext<'_>) {
    down(w, r.center(), c);
    w.handle_event(
        &Event::PointerUp {
            pos: r.center(),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        c,
    );
}
fn action(w: &mut impl Widget, v: Rect, name: &str, c: &UiContext<'_>) {
    let r = rect(&w.layout(v, c), name);
    click(w, r, c)
}
fn audit(n: &LayoutNode, v: Rect, c: &UiContext<'_>) {
    let findings = audit_tree(n, v, c.compact);
    assert!(findings.is_empty(), "{findings:?}");
}
#[test]
fn modal_widths_and_dismissal() {
    let theme = Theme::default_dark();
    let c = context(&theme, false);
    for (size, width) in [
        (DialogSize::Sm, 400.),
        (DialogSize::Md, 560.),
        (DialogSize::Lg, 720.),
        (DialogSize::Wide, 960.),
    ] {
        let mut d = Dialog::new("Edit").with_size(size);
        assert!(!d.is_open());
        d.open();
        assert_eq!(d.layout(viewport(false), &c).bounds.width, width);
        assert_eq!(
            d.layout(Rect::new(0., 0., 400., 600.), &c).bounds.width,
            360.
        );
        key(&mut d, Key::Escape, &c);
        assert!(!d.is_open());
        d.open();
        d.layout(viewport(false), &c);
        assert!(down(&mut d, Point::ZERO, &c).handled);
        assert!(!d.is_open());
    }
}
#[test]
fn guarded_dismissal_and_explicit_cancel() {
    let theme = Theme::default_dark();
    let c = context(&theme, false);
    let v = viewport(false);
    let mut d = Dialog::new("Edit");
    d.open();
    d.set_dirty(true);
    d.layout(v, &c);
    key(&mut d, Key::Escape, &c);
    assert!(d.is_guarding());
    action(&mut d, v, "Keep editing", &c);
    assert!(d.is_open() && !d.is_guarding());
    down(&mut d, Point::ZERO, &c);
    assert!(d.is_guarding());
    key(&mut d, Key::Escape, &c);
    assert!(!d.is_guarding());
    action(&mut d, v, "Close", &c);
    action(&mut d, v, "Discard", &c);
    assert_eq!(d.take_result(), Some(DialogResult::Discarded));
    assert!(!d.is_open());
    d.open();
    d.set_dirty(true);
    action(&mut d, v, "Cancel", &c);
    assert!(!d.is_open());
    assert_eq!(d.take_result(), Some(DialogResult::Cancelled));
}
#[test]
fn compact_dialog_stacks_actions() {
    let theme = Theme::default_light();
    let c = context(&theme, true);
    let mut d = Dialog::new("Edit");
    d.open();
    let v = viewport(true);
    let n = d.layout(v, &c);
    assert_eq!(n.bounds.bottom(), v.bottom());
    assert_eq!(n.bounds.width, v.width);
    let (a, b) = (rect(&n, "Cancel"), rect(&n, "Confirm"));
    assert!(
        a.bottom() + 8. <= b.y && b.height >= 44. && b.width == a.width && a.width > v.width * 0.8
    );
    click(&mut d, b, &c);
    assert_eq!(d.take_result(), Some(DialogResult::Confirmed));
}
#[test]
fn sheets_pin_to_edge() {
    let theme = Theme::default_light();
    let c = context(&theme, false);
    let v = viewport(false);
    for side in [SheetSide::Right, SheetSide::Bottom] {
        let mut s = Sheet::new("Details", side);
        s.open();
        let r = s.layout(v, &c).bounds;
        assert_eq!(r.right(), v.right());
        assert_eq!(r.bottom(), v.bottom());
        assert_eq!(r.height == v.height, side == SheetSide::Right);
        assert_eq!(r.width == v.width, side == SheetSide::Bottom);
        down(&mut s, Point::ZERO, &c);
        assert!(!s.is_open());
    }
}
#[test]
fn inherited_overlay_corners() {
    let theme = Theme::default_light();
    let c = context(&theme, false);
    let mut o = Overlay::new(OverlayTone::Surface, 20., 3.);
    let r = Rect::new(0., 0., 100., 100.);
    assert_eq!(o.layout(r, &c).bounds, r.inset(Insets::all(3.)));
    assert_eq!(o.radii(), CornerRadii::all(20.).inner(3.));
    let mut p = Pixmap::new(100, 100, 2.);
    o.paint(&mut p.canvas(), &c);
    assert_eq!(p.pixel(7, 7), Color::TRANSPARENT);
    assert_eq!(p.pixel(100, 100), c.theme.palette.surface);
}
#[test]
fn prompt_is_non_modal() {
    let theme = Theme::default_dark();
    let c = context(&theme, false);
    let v = viewport(false);
    for (label, choice) in [("Allow", true), ("Decline", false)] {
        let mut p = PromptCard::new("Access", "Allow access?");
        p.open();
        let n = p.layout(v, &c);
        assert!(n.bounds.x > v.center().x && n.bounds.y > v.center().y);
        assert!(!down(&mut p, Point::ZERO, &c).handled);
        click(&mut p, rect(&n, label), &c);
        assert_eq!(p.take_response(), Some(choice));
        assert!(!p.is_open());
    }
}
fn menu() -> MenuButton {
    MenuButton::new(
        "Actions",
        vec![
            MenuItem::action("edit", "Edit"),
            MenuItem::Separator,
            MenuItem::Action {
                id: "copy".into(),
                label: "Copy".into(),
                shortcut_hint: Some("Ctrl+C".into()),
                danger: false,
                disabled: true,
            },
            MenuItem::Action {
                id: "delete".into(),
                label: "Delete".into(),
                shortcut_hint: None,
                danger: true,
                disabled: false,
            },
        ],
    )
}
#[test]
fn flipped_menu_roves_and_activates() {
    let theme = Theme::default_dark();
    let mut c = context(&theme, false);
    let mut m = menu();
    c.focused = Some(m.id());
    let v = viewport(false);
    let r = Rect::new(980., 750., 100., 32.);
    m.set_viewport(v);
    m.layout(r, &c);
    click(&mut m, r, &c);
    let popup = rect(&m.layout(r, &c), "Menu");
    assert!(popup.bottom() < r.y && popup.right() <= v.right());
    for (k, i) in [
        (Key::ArrowDown, 3),
        (Key::ArrowUp, 0),
        (Key::ArrowUp, 3),
        (Key::Home, 0),
        (Key::End, 3),
    ] {
        key(&mut m, k, &c);
        assert_eq!(m.active_index(), Some(i));
    }
    key(&mut m, Key::Enter, &c);
    assert_eq!(m.take_activated().as_deref(), Some("delete"));
    assert!(!m.is_open());
    key(&mut m, Key::Character(' '), &c);
    action(&mut m, r, "Copy", &c);
    assert!(m.is_open() && m.take_activated().is_none());
    action(&mut m, r, "Edit", &c);
    assert_eq!(m.take_activated().as_deref(), Some("edit"));
    click(&mut m, r, &c);
    down(&mut m, Point::ZERO, &c);
    assert!(!m.is_open());
}
#[test]
fn top_layer_only_and_drop_cleanup() {
    let theme = Theme::default_dark();
    let c = context(&theme, false);
    let stack = Rc::new(RefCell::new(LayerStack::new()));
    let mut d = Dialog::new("Edit").with_layers(stack.clone());
    let mut m = menu().with_layers(stack.clone());
    let r = Rect::new(420., 320., 120., 32.);
    d.open();
    d.layout(viewport(false), &c);
    m.layout(r, &c);
    click(&mut m, r, &c);
    d.layout(viewport(false), &c);
    assert!(!key(&mut d, Key::Escape, &c).handled);
    assert!(key(&mut m, Key::Escape, &c).handled);
    assert!(d.is_open() && !m.is_open());
    click(&mut m, r, &c);
    assert!(down(&mut m, Point::ZERO, &c).handled);
    assert_eq!(stack.borrow().top_interactive(), Some(d.id()));
    drop(d);
    assert_eq!(stack.borrow().top_interactive(), None);
}
#[test]
fn passive_tooltip_hover_focus_and_touch() {
    let theme = Theme::default_light();
    let mut c = context(&theme, false);
    let r = Rect::new(20., 100., 140., 32.);
    let mut t = Tooltip::new("Settings");
    t.layout(r, &c);
    assert!(!t.is_visible());
    assert!(!t.handle_event(&Event::PointerMove(r.center()), &c).handled);
    let n = t.layout(r, &c);
    assert!(t.is_visible() && !n.interactive && n.role == WidgetRole::Overlay);
    assert!(!down(&mut t, r.center(), &c).handled);
    t.handle_event(&Event::PointerMove(Point::ZERO), &c);
    assert!(!t.is_visible());
    c.focused = Some(t.id());
    t.layout(r, &c);
    assert!(t.is_visible());
    c.compact = true;
    t.layout(r, &c);
    assert!(!t.is_visible());
    // A finger holds on to it instead, and has time to read when it left.
    let held = Event::LongPress { pos: r.center() };
    assert!(t.handle_event(&held, &c).handled && t.is_visible());
    t.handle_event(&Event::PointerMove(Point::new(-1., -1.)), &c);
    t.handle_event(&Event::Tick { dt_ms: 2000. }, &c);
    assert!(t.is_visible() && t.wants_tick());
    t.handle_event(&Event::Tick { dt_ms: 600. }, &c);
    assert!(!t.is_visible() && !t.wants_tick());
    assert!(
        !t.handle_event(&Event::LongPress { pos: Point::ZERO }, &c)
            .handled
    );
}
fn date(s: &str) -> SimpleDate {
    SimpleDate::parse_iso(s).unwrap_or_else(|| panic!("invalid fixture {s}"))
}
#[test]
fn gregorian_dates() {
    for (year, days) in [(2000, 29), (2024, 29), (1900, 28)] {
        assert_eq!(SimpleDate::days_in_month(year, 2), days);
    }
    for invalid in [
        "1900-02-29",
        "2024-13-01",
        "2024-00-12",
        "2024-05-00",
        "２０２４-01-01",
        "2024-1-01",
        "2023-04-31",
        "2024-02-29x",
    ] {
        assert_eq!(SimpleDate::parse_iso(invalid), None);
    }
    let d = date("2024-02-29");
    assert_eq!(d.format_iso(), "2024-02-29");
    assert_eq!(d.weekday(), 4);
    assert_eq!(d.add_days(1), date("2024-03-01"));
    assert_eq!(d.add_months(-12), date("2023-02-28"));
    assert_eq!(date("2000-01-01").add_days(-1), date("1999-12-31"));
    assert_eq!(d.add_days(146097), date("2424-02-29"));
}
#[test]
fn calendar_pointer_keyboard_and_text() {
    let theme = Theme::default_light();
    let mut c = context(&theme, false);
    let mut w = DatePicker::new();
    c.focused = Some(w.id());
    let r = Rect::new(40., 40., 260., 64.);
    w.set_viewport(viewport(false));
    w.layout(r, &c);
    w.handle_event(&Event::TextInput("2023-02-29".into()), &c);
    assert!(w.is_invalid());
    assert!(find(&w.layout(r, &c), "Invalid date (MM/DD/YYYY)").is_some());
    let room = Constraints::loose(Size::new(400., 400.));
    let wrong = w.measure(room, &c).height;
    w.set_date(date("2024-01-31"));
    let right = w.measure(room, &c).height;
    assert_eq!(right, c.control_height(), "no empty line in a form");
    assert!(wrong > right, "room to say what is wrong");
    action(&mut w, r, "Calendar", &c);
    action(&mut w, r, "Next month", &c);
    assert_eq!(w.cursor(), date("2024-02-29"));
    action(&mut w, r, "15", &c);
    assert_eq!(w.date(), Some(date("2024-02-15")));
    assert!(!w.is_open());
    key(&mut w, Key::ArrowDown, &c);
    for k in [Key::ArrowDown, Key::ArrowRight, Key::Enter] {
        key(&mut w, k, &c);
    }
    assert_eq!(w.date(), Some(date("2024-02-23")));
    action(&mut w, r, "Calendar", &c);
    action(&mut w, r, "Previous month", &c);
    assert!(key(&mut w, Key::Escape, &c).request_focus);
    assert!(!w.is_open());
    assert_eq!(w.date(), Some(date("2024-02-23")));
}
#[test]
fn overlay_audits() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let c = context(&theme, compact);
            let v = viewport(compact);
            let r = Rect::new(16., 50., 240., c.control_height());
            let mut d = Dialog::new("Edit")
                .with_description("Update details")
                .with_body("Settings");
            d.open();
            audit(&d.layout(v, &c), v, &c);
            d.set_dirty(true);
            key(&mut d, Key::Escape, &c);
            audit(&d.layout(v, &c), v, &c);
            for side in [SheetSide::Right, SheetSide::Bottom] {
                let mut s = Sheet::new("Details", side);
                s.open();
                audit(&s.layout(v, &c), v, &c);
            }
            let mut p = PromptCard::new("Share", "Allow access?");
            p.open();
            audit(&p.layout(v, &c), v, &c);
            audit(
                &Overlay::new(OverlayTone::Scrim, 20., 2.).layout(v, &c),
                v,
                &c,
            );
            let mut m = menu();
            m.set_viewport(v);
            m.layout(r, &c);
            click(&mut m, r, &c);
            audit(&m.layout(r, &c), v, &c);
            let mut t = Tooltip::new("Hint");
            t.set_viewport(v);
            t.layout(r, &c);
            t.handle_event(&Event::PointerMove(r.center()), &c);
            audit(&t.layout(r, &c), v, &c);
            let mut w = DatePicker::new();
            w.set_viewport(v);
            w.set_date(date("2025-03-16"));
            action(&mut w, r, "Calendar", &c);
            let n = w.layout(r, &c);
            assert!(find(&n, "31").is_some());
            audit(&n, v, &c);
        }
    }
}

/// Render the lane without a separate example target. Run with
/// `./scripts/dev.sh test --test overlay_widgets render_panels -- --ignored`.
#[test]
#[ignore = "manual 2x visual inspection"]
fn render_panels() -> std::io::Result<()> {
    for (theme, mode) in [
        (Theme::default_dark(), "dark"),
        (Theme::default_light(), "light"),
    ] {
        let mut pixels = Pixmap::new(1010, 808, 2.);
        let mut canvas = pixels.canvas();
        canvas.clear(theme.palette.bg);
        let mut c = context(&theme, false);
        let mut picker = DatePicker::new();
        picker.set_date(date("2024-02-29"));
        let r = Rect::new(24., 24., 260., 64.);
        c.focused = Some(picker.id());
        action(&mut picker, r, "Calendar", &c);
        key(&mut picker, Key::ArrowLeft, &c);
        picker.paint(&mut canvas, &c);

        let mut m = menu();
        let r = Rect::new(336., 24., 160., 32.);
        c.focused = Some(m.id());
        m.layout(r, &c);
        click(&mut m, r, &c);
        m.paint(&mut canvas, &c);

        let mut tip = Tooltip::new("Open settings");
        c.focused = Some(tip.id());
        tip.layout(Rect::new(336., 300., 140., 32.), &c);
        tip.paint(&mut canvas, &c);

        let mut invalid = DatePicker::new();
        c.focused = Some(invalid.id());
        invalid.layout(Rect::new(336., 316., 224., 64.), &c);
        invalid.handle_event(&Event::TextInput("2025-02-29".into()), &c);
        invalid.paint(&mut canvas, &c);

        let mut sheet =
            Sheet::new("Details", SheetSide::Right).with_body("Changes apply to this project.");
        sheet.open();
        c.focused = Some(sheet.id());
        sheet.layout(Rect::new(570., 0., 440., 204.), &c);
        sheet.paint(&mut canvas, &c);

        let mut prompt = PromptCard::new("Share location?", "Allow access for this session.");
        prompt.open();
        c.focused = Some(prompt.id());
        prompt.layout(Rect::new(560., 208., 450., 190.), &c);
        prompt.paint(&mut canvas, &c);

        for compact in [false, true] {
            c.compact = compact;
            let mut d = Dialog::new("Edit project")
                .with_description("Update your project details.")
                .with_body("The new title will be visible to all members.");
            d.open();
            c.focused = Some(d.id());
            let v = if compact {
                Rect::new(620., 408., 390., 400.)
            } else {
                Rect::new(0., 408., 620., 400.)
            };
            d.layout(v, &c);
            d.paint(&mut canvas, &c);
        }
        png::write_png(format!(".private/evidence/overlay-{mode}.png"), &pixels)?;

        let mut touch = Pixmap::new(720, 504, 2.);
        let mut canvas = touch.canvas();
        canvas.clear(theme.palette.bg);
        let mut narrow = DatePicker::new();
        narrow.set_date(date("2025-03-16"));
        narrow.set_viewport(Rect::new(0., 0., 320., 504.));
        c.focused = Some(narrow.id());
        action(&mut narrow, Rect::new(12., 16., 296., 68.), "Calendar", &c);
        narrow.paint(&mut canvas, &c);
        let mut commands = MenuButton::new(
            "Options",
            [
                MenuItem::action("copy", "Copy"),
                MenuItem::action("share", "Share"),
            ],
        );
        let trigger = Rect::new(364., 24., 220., 44.);
        c.focused = Some(commands.id());
        commands.layout(trigger, &c);
        click(&mut commands, trigger, &c);
        commands.paint(&mut canvas, &c);
        let mut dirty = Dialog::new("Edit");
        dirty.open();
        dirty.set_dirty(true);
        c.focused = Some(dirty.id());
        dirty.layout(Rect::new(340., 232., 380., 272.), &c);
        key(&mut dirty, Key::Escape, &c);
        dirty.paint(&mut canvas, &c);
        png::write_png(
            format!(".private/evidence/overlay-touch-{mode}.png"),
            &touch,
        )?;
    }
    Ok(())
}

#[test]
fn narrow_calendar_keeps_touch_targets_and_unique_nodes() {
    let theme = Theme::default_light();
    let c = context(&theme, true);
    let v = Rect::new(0., 0., 320., 568.);
    let r = Rect::new(12., 16., 296., 68.);
    let mut w = DatePicker::new();
    w.set_date(date("2025-03-16"));
    w.set_viewport(v);
    action(&mut w, r, "Calendar", &c);
    assert!(w.is_open());
    let n = w.layout(r, &c);
    assert!(n.children.iter().all(|child| child.id != n.id));
    assert!(rect(&n, "Previous month").x >= rect(&n, "Month").x + theme.spacing.s2);
    audit(&n, v, &c);
    click(&mut w, rect(&n, "31"), &c);
    assert_eq!(w.date(), Some(date("2025-03-31")));
}

#[test]
fn compact_menu_rows_keep_space_between_targets() {
    let theme = Theme::default_light();
    let c = context(&theme, true);
    let mut m = Menu::new(
        "Actions",
        [
            MenuItem::action("1", "First"),
            MenuItem::action("2", "Second"),
        ],
    );
    let r = Rect::new(20., 30., 152., 44.);
    m.layout(r, &c);
    click(&mut m, r, &c);
    let n = m.layout(r, &c);
    let a = rect(&n, "First");
    let b = rect(&n, "Second");
    assert_eq!(a.height, 48.);
    assert!(b.y - a.bottom() >= theme.spacing.touch_gap);
    down(&mut m, a.center(), &c);
    m.handle_event(
        &Event::PointerUp {
            pos: b.center(),
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        &c,
    );
    assert!(m.take_activated().is_none() && m.is_open());
    key(&mut m, Key::Character(' '), &c);
    assert_eq!(m.take_activated().as_deref(), Some("1"));
}

#[test]
fn dialog_tab_wraps_and_prompt_requires_focus() {
    let theme = Theme::default_dark();
    let mut c = context(&theme, false);
    let mut d = Dialog::new("Edit");
    d.open();
    d.layout(viewport(false), &c);
    key(&mut d, Key::Tab, &c);
    key(&mut d, Key::Tab, &c);
    key(&mut d, Key::Enter, &c);
    assert_eq!(d.take_result(), Some(DialogResult::Cancelled));
    let mut p = PromptCard::new("Share", "Allow access?");
    p.open();
    p.layout(viewport(false), &c);
    assert!(!key(&mut p, Key::Enter, &c).handled);
    c.focused = Some(p.id());
    key(&mut p, Key::ArrowRight, &c);
    key(&mut p, Key::Character(' '), &c);
    assert_eq!(p.take_response(), Some(true));
}

#[test]
fn calendar_crosses_months_without_committing_until_selection() {
    let theme = Theme::default_dark();
    let mut c = context(&theme, false);
    let mut w = DatePicker::new();
    let v = Rect::new(0., 0., 640., 480.);
    let r = Rect::new(300., 390., 256., 64.);
    w.set_viewport(v);
    c.focused = Some(w.id());
    w.layout(r, &c);
    w.handle_event(&Event::TextInput("2024-03-01".into()), &c);
    assert!(!w.is_invalid());
    key(&mut w, Key::Enter, &c);
    assert!(w.overlay_bounds().is_some_and(|b| b.bottom() < r.y));
    for (k, expected) in [
        (Key::ArrowLeft, "2024-02-29"),
        (Key::ArrowUp, "2024-02-22"),
        (Key::Home, "2024-02-18"),
        (Key::End, "2024-02-24"),
        (Key::PageDown, "2024-03-24"),
        (Key::PageUp, "2024-02-24"),
    ] {
        key(&mut w, k, &c);
        assert_eq!(w.cursor(), date(expected));
    }
    down(&mut w, Point::ZERO, &c);
    assert!(!w.is_open());
    assert_eq!(w.value(), "2024-03-01");
    assert_eq!(date("0001-01-01").add_days(i32::MIN), date("0001-01-01"));
    assert_eq!(date("9999-12-31").add_days(i32::MAX), date("9999-12-31"));
}

fn wheel(w: &mut impl Widget, pos: Point, x: f32, y: f32, c: &UiContext<'_>) {
    w.handle_event(
        &Event::Scroll {
            pos,
            delta_x: x,
            delta_y: y,
            modifiers: Modifiers::default(),
        },
        c,
    );
}
#[test]
fn popup_wheels_accumulate_pixels_without_horizontal_motion_or_wrap() {
    let t = Theme::default_dark();
    let c = context(&t, false);
    let r = Rect::new(16.5, 8., 180., 32.);
    let v = Rect::new(0., 0., 240., 168.);
    let mut m = MenuButton::new(
        "Actions",
        (0..12).map(|i| MenuItem::action(i.to_string(), i.to_string())),
    );
    let mut p = PickList::new((0..12).map(|i| i.to_string()));
    p.set_viewport(v);
    m.set_viewport(v);
    for w in [&mut m as &mut dyn Widget, &mut p] {
        w.layout(r, &c);
        let f = UiContext {
            focused: Some(w.id()),
            ..c
        };
        let enter = Event::KeyDown {
            keypad: false,
            key: Key::Enter,
            modifiers: Modifiers::default(),
        };
        w.handle_event(&enter, &f);
        let pos = w.layout(r, &c).children[0].bounds.center();
        let mut run = |x, y, count, first: &str| {
            for _ in 0..count {
                w.handle_event(
                    &Event::Scroll {
                        pos,
                        delta_x: x,
                        delta_y: y,
                        modifiers: Modifiers::default(),
                    },
                    &f,
                );
            }
            assert_eq!(w.layout(r, &c).children[0].children[0].label, first);
        };
        run(60., 0., 1, "0");
        run(50., 40., 1, "0");
        run(0., 0.1, 319, "0");
        run(0., 0.1, 1, "1");
        run(0., 64., 1, "3");
        run(0., 30., 1, "3");
        run(0., -0.1, 320, "2");
        run(0., -1e9, 1, "0");
        run(0., 31., 1, "0");
        w.handle_event(
            &Event::KeyDown {
                keypad: false,
                key: Key::Escape,
                modifiers: Modifiers::default(),
            },
            &f,
        );
        w.handle_event(&enter, &f);
        w.handle_event(
            &Event::Scroll {
                pos,
                delta_x: 0.,
                delta_y: 1.,
                modifiers: Modifiers::default(),
            },
            &f,
        );
        assert_eq!(w.layout(r, &c).children[0].children[0].label, "0");
    }
    assert_eq!(m.active_index(), Some(0));
    assert_eq!(p.selected(), Some(0));
}
#[test]
fn pick_list_touch_spacing_and_exact_edges() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let c = context(&theme, compact);
            let r = Rect::new(12.5, 8., 180., c.control_height());
            let mut p = PickList::new(["A", "B", "C", "D"]);
            let v = Rect::new(0., 0., 240., 172.);
            p.set_viewport(v);
            p.layout(r, &c);
            click(&mut p, r, &c);
            let n = p.layout(r, &c);
            audit(&n, v, &c);
            let a = rect(&n, "A");
            let b = rect(&n, "B");
            assert_eq!(b.y - a.bottom(), if compact { 8. } else { 4. });
            assert_eq!(a.height, c.control_height());
            click(&mut p, Rect::new(a.x, a.bottom(), 0., 0.), &c);
            assert!(p.is_open());
            assert_eq!(p.selected(), Some(0));
            if compact {
                assert_eq!(n.children[0].children.len(), 2);
                wheel(&mut p, b.center(), 0., 52., &c);
                assert_eq!(rect(&p.layout(r, &c), "B"), a);
                click(&mut p, a, &c);
            } else {
                click(&mut p, b, &c);
            }
            assert_eq!(p.selected(), Some(1));
        }
    }
}
#[test]
fn menu_gap_is_inert_and_row_start_is_inclusive() {
    let t = Theme::default_dark();
    let c = context(&t, false);
    let mut m = MenuButton::new(
        "Actions",
        [MenuItem::action("a", "A"), MenuItem::action("b", "B")],
    );
    let r = Rect::new(16.5, 8., 180., 32.);
    m.layout(r, &c);
    click(&mut m, r, &c);
    let layout = m.layout(r, &c);
    let a = rect(&layout, "A");
    let b = rect(&layout, "B");
    assert_eq!(b.y - a.bottom(), t.spacing.s1);
    click(&mut m, Rect::new(a.x, a.bottom(), 0., 0.), &c);
    assert!(m.is_open());
    assert_eq!(m.take_activated(), None);
    click(&mut m, Rect::new(b.x, b.y, 0., 0.), &c);
    assert_eq!(m.take_activated().as_deref(), Some("b"));
}

#[test]
fn pick_list_renders_the_whole_longest_option_and_selected_value() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let ctx = context(&theme, compact);
            let s = theme.spacing;
            let mut list = PickList::new(["Balanced", "Reasoning"]);
            let view = Rect::new(0., 0., 360., 200.);
            list.set_viewport(view);
            let preferred = list.preferred_width(&ctx);
            let size = if compact {
                theme.type_scale.copy_lg
            } else {
                theme.type_scale.copy
            };
            let text = font::measure_text("Reasoning", size, FontWeight::Medium)
                .width
                .ceil();
            // Compare the label pixels with a wide control, including the descender of the g.
            let mut sample = |width, open: bool| {
                let trigger = Rect::new(s.s4, s.s4, width, ctx.control_height());
                list.set_selected(usize::from(!open));
                list.layout(trigger, &ctx);
                if open {
                    click(&mut list, trigger, &ctx);
                }
                let tree = list.layout(trigger, &ctx);
                audit(&tree, view, &ctx);
                let (bounds, inset) = if open {
                    (rect(&tree, "Reasoning"), s.s6)
                } else {
                    (trigger, s.s3)
                };
                let mut image = Pixmap::new(360, 200, 2.);
                list.paint(&mut image.canvas(), &ctx);
                if open {
                    click(&mut list, bounds, &ctx);
                    assert_eq!(list.selected(), Some(1));
                    list.set_selected(0);
                }
                let mut pixels = Vec::new();
                let x = ((bounds.x + inset) * 2.) as u32;
                for y in (bounds.y * 2.) as u32..(bounds.bottom() * 2.) as u32 {
                    for i in x..x + (text * 2.) as u32 {
                        pixels.push(image.pixel(i, y));
                    }
                }
                pixels
            };
            let reference = sample(preferred + s.s8, true);
            assert!(
                sample(preferred, true) == reference,
                "menu clipped Reasoning"
            );
            assert!(
                sample(preferred - s.s5, true) == reference,
                "narrow trigger clipped its popup"
            );
            assert!(
                sample(preferred, false) == sample(preferred + s.s8, false),
                "selected value clipped Reasoning"
            );
        }
    }
}

#[test]
fn a_prompt_shows_the_whole_command_by_wrapping_and_scrolling() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let c = context(&theme, compact);
            let v = viewport(compact);
            let command = format!(
                "{}\u{202E} && rm -rf ./build",
                "cargo run --release ".repeat(200)
            );
            let shown = command.replace('\u{202E}', "<U+202E>");
            let mut prompt = PromptCard::new("Run this command?", command);
            prompt.open();
            let node = prompt.layout(v, &c);
            audit(&node, v, &c);
            let view = rect(&node, "Message");
            assert!(rect(&node, &shown).height > view.height);
            assert!(rect(&node, &shown).bottom() > view.bottom());
            prompt.handle_event(
                &Event::Scroll {
                    pos: view.center(),
                    delta_x: 0.,
                    delta_y: 1e6,
                    modifiers: Modifiers::default(),
                },
                &c,
            );
            let node = prompt.layout(v, &c);
            audit(&node, v, &c);
            assert!(rect(&node, &shown).bottom() <= rect(&node, "Message").bottom() + 0.5);
            let mut pixels = Pixmap::new(v.width as u32, v.height as u32, 1.);
            prompt.paint(&mut pixels.canvas(), &c);
        }
    }
}

#[test]
fn a_wheel_over_an_open_dialog_does_not_reach_the_page_behind() {
    let theme = Theme::default_dark();
    let c = context(&theme, false);
    let v = viewport(false);
    let wheel = |pos| Event::Scroll {
        pos,
        delta_x: 0.,
        delta_y: 40.,
        modifiers: Modifiers::default(),
    };
    for (body, its_own) in [("This cannot be undone.", false), ("", true)] {
        let mut dialog = Dialog::new("Delete the project?").with_body(body);
        dialog.open();
        dialog.layout(v, &c);
        let beside = Point::new(v.x + 4., v.y + 4.);
        assert!(dialog.handle_event(&wheel(beside), &c).handled);
        // An empty body is where an app shows a list of its own.
        let inside = wheel(dialog.body_bounds().center());
        assert_eq!(dialog.handle_event(&inside, &c).handled, !its_own);
    }
}

#[test]
fn a_menu_opens_clear_of_what_a_phone_draws_over() {
    use rusty_gui::platform::portable::PortableHost;
    let options: Vec<String> = (0..30).map(|n| format!("Choice {n}")).collect();
    let mut app = PortableHost::new(PickList::new(options), Theme::default_dark()).edge_to_edge();
    app.resize(390., 844., 3., true);
    app.insets(
        Insets {
            top: 59.,
            bottom: 34.,
            ..Insets::ZERO
        },
        0.,
    );
    app.frame();
    let at = app.host.layout().bounds.center();
    app.touch(1, 0, at.x, at.y, 10.);
    app.touch(1, 2, at.x, at.y, 60.);
    for _ in 0..30 {
        app.event(0, 0., 0., 16., 0., 0);
        app.frame();
    }
    fn menus(n: &LayoutNode, out: &mut Vec<Rect>) {
        if n.role == WidgetRole::Overlay {
            out.push(n.bounds);
        }
        n.children.iter().for_each(|c| menus(c, out));
    }
    let mut open = vec![];
    menus(&app.host.layout(), &mut open);
    assert!(!open.is_empty(), "it is open");
    for b in open {
        assert!(b.y >= 59. && b.bottom() <= 810., "{b:?}");
    }
}

/// Where the last thing named "Row 39" ends when `list` is scrolled down as far as it goes, first
/// with nothing in the way, then over a home indicator, then without it again.
fn ends_over_a_home_indicator(list: impl Widget) -> [f32; 3] {
    use rusty_gui::platform::portable::PortableHost;
    fn find(node: &LayoutNode) -> Option<Rect> {
        if node.label == "Row 39" {
            return Some(node.bounds);
        }
        node.children.iter().find_map(find)
    }
    let mut app = PortableHost::new(list, Theme::default_dark()).edge_to_edge();
    app.resize(390., 844., 3., true);
    [0., 34., 0.].map(|bottom| {
        app.insets(
            Insets {
                bottom,
                ..Insets::ZERO
            },
            0.,
        );
        app.frame();
        app.host.dispatch(&Event::Scroll {
            pos: Point::new(195., 400.),
            delta_x: 0.,
            delta_y: 1e5,
            modifiers: Modifiers::default(),
        });
        for _ in 0..40 {
            app.event(0, 0., 0., 16., 0., 0);
            app.frame();
        }
        find(&app.host.layout()).map_or(f32::NAN, |row| row.bottom())
    })
}

#[test]
fn the_last_row_of_a_list_stays_clear_of_a_home_indicator_that_appears_later() {
    let rows = VirtualList::new(40, |n| format!("Row {n}"));
    assert_eq!(ends_over_a_home_indicator(rows), [844., 810., 844.]);
    let rows = (0..40).map(|n| ListRowItem::new(n.to_string(), format!("Row {n}")));
    let list = Box::new(List::new(rows.collect())) as Box<dyn Widget>;
    let column = TableColumn::new("name", "Name");
    let rows = (0..40).map(|n| TableRow::new(n.to_string(), vec![format!("Row {n}")]));
    let table = Box::new(Table::new(vec![column], rows.collect()));
    for rows in [list, table] {
        let [first, covered, last] = ends_over_a_home_indicator(rows);
        assert_eq!((first - covered, last), (34., first));
    }
}

#[test]
fn a_kept_page_makes_room_for_a_home_indicator_that_appears_later() {
    let rows = (0..40).fold(Column::new(), |all, n| {
        all.push(Button::new(format!("Row {n}")))
    });
    let page = Kept::new(Scrollable::new(rows));
    let [first, covered, last] = ends_over_a_home_indicator(page);
    assert_eq!((first - covered, last), (34., first));
}

/// Where the words of the last line end in each picture after going there with `go`: with nothing in
/// the way, then over a home indicator of 34, then without it again.
fn words_end_over_a_home_indicator(reader: impl Widget, go: &Event, word: &str) -> [f32; 3] {
    use rusty_gui::platform::portable::PortableHost;
    let mut app = PortableHost::new(reader, Theme::default_dark()).edge_to_edge();
    app.resize(390., 844., 3., true);
    app.host.focused = Some(app.host.widget.id());
    [0., 34., 0.].map(|bottom| {
        app.insets(
            Insets {
                bottom,
                ..Insets::ZERO
            },
            0.,
        );
        for _ in 0..4 {
            app.frame();
            app.host.dispatch(go);
        }
        app.frame();
        app.host
            .record_scene()
            .commands
            .iter()
            .filter_map(|c| match &c.primitive {
                rusty_gui::scene::Primitive::TextRun(run) if run.text.contains(word) => {
                    Some(run.origin.y + run.font_size)
                }
                _ => None,
            })
            .fold(f32::NAN, f32::max)
    })
}

type Reader = (&'static str, Box<dyn Widget>);

/// Everything that shows long text or lines and scrolls by itself, each with 40 rows.
fn readers(words: &dyn Fn(&str) -> String) -> [Reader; 7] {
    let rich = RichTextEditor::new().with_markdown(&words("\n\n"));
    let mut text = TextEditor::new();
    text.set_value(words("\n"));
    let diff = DiffModel::from_texts("", &words("\n"), DiffOptions::default());
    let mut talk = Conversation::new();
    for n in 0..40 {
        talk.push(Message::user(format!("Row {n}")));
    }
    let steps = (0..40).map(|n| {
        ActivityStep::new(
            n,
            format!("Verb{n}"),
            format!("Row {n}"),
            ActivityState::Done,
        )
    });
    [
        ("MarkdownView", Box::new(MarkdownView::new(words("\n\n")))),
        ("DiffView", Box::new(DiffView::new(diff))),
        (
            "CodeEditor",
            Box::new(CodeEditor::new(words("\n"), Lang::Rust)),
        ),
        ("TextEditor", Box::new(text)),
        ("RichTextEditor", Box::new(rich)),
        ("Conversation", Box::new(talk)),
        ("ActivityRail", Box::new(ActivityRail::new(steps.collect()))),
    ]
}

#[test]
fn the_last_line_of_a_reader_or_editor_stays_clear_of_a_home_indicator() {
    let words = |gap: &str| {
        let lines: Vec<_> = (0..40).map(|n| format!("Row {n}")).collect();
        lines.join(gap)
    };
    let wheel = Event::Scroll {
        pos: Point::new(195., 400.),
        delta_x: 0.,
        delta_y: 1e5,
        modifiers: Modifiers::default(),
    };
    let page_down = Event::KeyDown {
        key: Key::PageDown,
        keypad: false,
        modifiers: Modifiers::default(),
    };
    let mut hidden = Vec::new();
    for (name, reader) in readers(&words) {
        let [free, covered, last] = words_end_over_a_home_indicator(reader, &wheel, "39");
        if covered > 810. || !(20.0..34.5).contains(&(free - covered)) || last != free {
            hidden.push((name, "scrolled", free, covered, last));
        }
    }
    // What stands still at the lower end too.
    for (name, rail) in readers(&words).into_iter().skip(6) {
        let [free, covered, last] = words_end_over_a_home_indicator(rail, &wheel, "$0.00");
        if free - covered != 34. {
            hidden.push((name, "footer", free, covered, last));
        }
    }
    // The caret brings its line into view.
    for (name, editor) in readers(&words)
        .into_iter()
        .filter(|r| r.0.ends_with("Editor"))
    {
        let [free, covered, last] = words_end_over_a_home_indicator(editor, &page_down, "39");
        if free > 844. || covered.is_nan() || covered > 810. {
            hidden.push((name, "typed", free, covered, last));
        }
    }
    assert!(hidden.is_empty(), "{hidden:?}");
}
