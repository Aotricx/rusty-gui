//! Demand-driven motion must not move hit targets or keep idle windows awake.
use rusty_gui::{layout_engine::ScrollAxes, *};
use std::{cell::RefCell, rc::Rc};

fn matrix(mut run: impl FnMut(&UiContext<'_>)) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            run(&UiContext {
                theme: &theme,
                compact,
                focused: None,
                scale_factor: 1.,
                focus_visible: true,
            });
        }
    }
}

fn reduced<'a>(c: &UiContext<'_>, theme: &'a mut Theme) -> UiContext<'a> {
    theme.motion.reduced = true;
    UiContext { theme, ..*c }
}

fn viewport(c: &UiContext<'_>) -> Rect {
    Rect::new(0., 0., if c.compact { 390. } else { 640. }, 480.)
}

fn audit(w: &mut dyn Widget, r: Rect, c: &UiContext<'_>) -> LayoutNode {
    let n = w.layout(r, c);
    let findings = audit_tree(&n, viewport(c), c.compact);
    assert!(findings.is_empty(), "{findings:?}");
    n
}

fn frame(w: &dyn Widget, c: &UiContext<'_>) -> Pixmap {
    let v = viewport(c);
    let mut pixels = Pixmap::new(v.width as u32, v.height as u32, c.scale_factor);
    w.paint(&mut pixels.canvas(), c);
    pixels
}

fn tick(w: &mut dyn Widget, dt_ms: f32, c: &UiContext<'_>) -> EventResponse {
    w.handle_event(&Event::Tick { dt_ms }, c)
}

fn press(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

fn click(w: &mut dyn Widget, pos: Point, c: &UiContext<'_>) -> EventResponse {
    w.handle_event(&press(pos), c);
    w.handle_event(
        &Event::PointerUp {
            pos,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        c,
    )
}

fn escape(w: &mut dyn Widget, c: &UiContext<'_>) -> EventResponse {
    w.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::Escape,
            modifiers: Modifiers::default(),
        },
        c,
    )
}

fn check_entrance(w: &mut dyn Widget, r: Rect, duration: f32, c: &UiContext<'_>) -> Pixmap {
    let layout = audit(w, r, c);
    let start = frame(w, c);
    let early = tick(w, duration / 4., c);
    assert!(
        early.request_tick && early.needs_repaint,
        "{}",
        layout.label
    );
    assert_eq!(audit(w, r, c), layout);
    let mid = frame(w, c);
    assert!(mid.data != start.data);
    assert!(
        w.handle_event(&Event::PointerMove(r.center()), c)
            .request_tick
    );
    assert!(tick(w, duration / 2., c).request_tick);
    let end = tick(w, duration / 4., c);
    assert!(end.needs_repaint && !end.request_tick);
    assert_eq!(audit(w, r, c), layout);
    let settled = frame(w, c);
    assert!(settled.data != mid.data);
    let idle = tick(w, 16., c);
    assert!(!idle.request_tick && !idle.needs_repaint);
    settled
}

#[test]
fn panel_entrances_preserve_geometry_and_static_rendering() {
    matrix(|c| {
        let v = viewport(c);
        let stack = Rc::new(RefCell::new(LayerStack::new()));
        let mut theme = c.theme.clone();
        let snap = &reduced(c, &mut theme);
        macro_rules! panel {
            ($widget:expr, $duration:expr) => {{
                let mut w = $widget.with_layers(stack.clone());
                w.open();
                audit(&mut w, v, c);
                let still = frame(&w, c);
                w.close();
                w.open();
                assert!(w.is_open());
                let settled = check_entrance(&mut w, v, $duration, c);
                assert!(settled.data == still.data);
                w.close();
                w.open();
                audit(&mut w, v, snap);
                assert!(frame(&w, snap).data == still.data);
                assert!(!tick(&mut w, 16., snap).request_tick);
                w.close();
                w.open();
                audit(&mut w, v, c);
                assert!(tick(&mut w, 16., c).request_tick);
                assert!(!escape(&mut w, c).request_tick);
                assert!(!w.is_open() && stack.borrow().top_interactive().is_none());
                assert!(!tick(&mut w, 16., c).request_tick);
            }};
        }
        panel!(Dialog::new("Edit"), 180.);
        panel!(PromptCard::new("Share", "Allow access?"), 180.);
        for side in [SheetSide::Right, SheetSide::Bottom] {
            panel!(Sheet::new("Details", side), 240.);
        }
    });
}

#[test]
fn popup_entrances_and_reduced_motion() {
    matrix(|c| {
        let mut theme = c.theme.clone();
        let snap = &reduced(c, &mut theme);
        let r = Rect::new(32., 380., 144., c.control_height());
        let mut menu = MenuButton::new("Actions", [MenuItem::action("edit", "Edit")]);
        let mut pop = Popover::new(Button::new("Show"), Button::new("Action"));
        menu.set_viewport(viewport(c));
        pop.set_viewport(viewport(c));
        for w in [&mut menu as &mut dyn Widget, &mut pop] {
            w.layout(r, c);
            assert!(click(w, r.center(), c).request_tick);
            let settled = check_entrance(w, r, 120., c);
            assert!(!escape(w, c).request_tick);
            assert!(!click(w, r.center(), snap).request_tick);
            w.handle_event(&Event::PointerMove(r.center()), snap);
            audit(w, r, snap);
            assert!(frame(w, snap).data == settled.data);
            assert!(!tick(w, 16., snap).request_tick);
        }
        let mut tip = Tooltip::new("Details");
        tip.layout(r, c);
        let hover = Event::PointerMove(r.center());
        assert_eq!(tip.handle_event(&hover, c).request_tick, !c.compact);
        assert_eq!(tip.is_visible(), !c.compact);
        audit(&mut tip, r, c);
        if !c.compact {
            assert!(tick(&mut tip, 30., c).request_tick);
            let mid = frame(&tip, c);
            let end = tick(&mut tip, 90., c);
            assert!(!end.request_tick && end.needs_repaint);
            let settled = frame(&tip, c);
            assert!(mid.data != settled.data);
            tip.handle_event(&Event::PointerMove(Point::ZERO), c);
            assert!(!tip.handle_event(&hover, snap).request_tick);
            assert!(settled.data == frame(&tip, snap).data);
        }
    });
}

fn wheel(pos: Point) -> Event {
    Event::Scroll {
        pos,
        delta_x: 0.,
        delta_y: 12.,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn scrollable_smooth_reveal_clamp_retarget_and_cancel() {
    matrix(|c| {
        let r = Rect::new(12., 12., 240., 160.);
        let mut view = Scrollable::new(Space::fixed(600., 900.)).with_axes(ScrollAxes::BOTH);
        audit(&mut view, r, c);
        let target = Point::new(200., 400.);
        assert!(view.scroll_to_smooth(target, c).request_tick);
        assert_eq!(view.state().offset_y, 0.);
        assert!(tick(&mut view, 90., c).request_tick);
        let mid = view.state();
        assert!(mid.offset_x > 0. && mid.offset_x < 200.);
        assert!(mid.offset_y > 0. && mid.offset_y < 400.);
        assert_eq!(
            audit(&mut view, r, c).children[0].bounds.y,
            r.y - mid.offset_y
        );
        view.scroll_to_smooth(target, c);
        let end = tick(&mut view, 90., c);
        assert!(end.needs_repaint && !end.request_tick);
        assert_eq!((view.state().offset_x, view.state().offset_y), (200., 400.));
        assert!(!view.scroll_to_smooth(target, c).request_tick);
        assert!(
            view.scroll_to_rect_smooth(Rect::new(30., 680., 20., 20.), c)
                .request_tick
        );
        assert!(!tick(&mut view, 180., c).request_tick);
        assert_eq!((view.state().offset_x, view.state().offset_y), (30., 540.));
        view.scroll_to_smooth(Point::ZERO, c);
        tick(&mut view, 60., c);
        let y = view.state().offset_y;
        assert!(!view.handle_event(&wheel(r.center()), c).request_tick);
        assert!(!tick(&mut view, 180., c).request_tick);
        assert_eq!(view.state().offset_y, y + 12.);
        view.scroll_to_smooth(Point::ZERO, c);
        let thumb = view.vertical_scrollbar().unwrap().thumb.center();
        assert!(!view.handle_event(&press(thumb), c).request_tick);
        let grabbed = view.state();
        assert!(!tick(&mut view, 90., c).request_tick);
        assert_eq!(view.state(), grabbed);
        view.handle_event(&Event::FocusLost, c);
        let mut theme = c.theme.clone();
        let snap = &reduced(c, &mut theme);
        let response = view.scroll_to_smooth(Point::new(1000., 1000.), snap);
        assert!(!response.request_tick && response.needs_repaint);
        assert_eq!((view.state().offset_x, view.state().offset_y), (360., 740.));
    });
}

#[test]
fn measured_list_scroll_is_bounded_and_interruptible() {
    matrix(|c| {
        let mut list = VirtualList::new(100_000, |i| i.to_string());
        let r = Rect::new(12., 12., 240., 160.);
        list.set_row_height(42, 90.);
        audit(&mut list, r, c);
        assert!(!list.scroll_to_row_smooth(100_000, c).request_tick);
        assert!(list.scroll_to_row_smooth(90_000, c).request_tick);
        assert!(tick(&mut list, 90., c).request_tick);
        assert!((1..90_000).contains(&list.visible_range().start));
        assert!(list.materialized_range().len() <= 11);
        audit(&mut list, r, c);
        let end = tick(&mut list, 90., c);
        assert!(end.needs_repaint && !end.request_tick);
        let layout = audit(&mut list, r, c);
        let row = layout.children.last().unwrap();
        assert_eq!(row.label, "90000");
        assert_eq!(row.bounds.bottom(), r.bottom());
        assert_eq!(list.selected_key(), None);
        assert!(list.scroll_to_row_smooth(0, c).request_tick);
        tick(&mut list, 45., c);
        assert!(!list.handle_event(&wheel(r.center()), c).request_tick);
        let after = audit(&mut list, r, c);
        assert!(!tick(&mut list, 180., c).request_tick);
        assert_eq!(after, audit(&mut list, r, c));
        let mut theme = c.theme.clone();
        let snap = &reduced(c, &mut theme);
        let response = list.scroll_to_row_smooth(0, snap);
        assert!(!response.request_tick && response.needs_repaint);
        assert_eq!(list.visible_range().start, 0);
        assert!(!tick(&mut list, 16., snap).request_tick);
    });
}

#[test]
fn first_animated_open_arms_frames_and_scrim_finishes_before_sheet() {
    matrix(|c| {
        let mut sheet = Sheet::new("Details", SheetSide::Right);
        let start = sheet.open_animated(c);
        assert!(start.needs_repaint && start.request_tick && sheet.is_open());
        let layout = audit(&mut sheet, viewport(c), c);
        let alpha = |w: &Sheet| frame(w, c).pixel(0, 0).a;
        assert_eq!(alpha(&sheet), 0);
        assert!(tick(&mut sheet, 90., c).request_tick);
        let mid = alpha(&sheet);
        assert!(mid > 0 && mid < c.theme.palette.scrim.a);
        assert!(tick(&mut sheet, 90., c).request_tick);
        assert_eq!(alpha(&sheet), c.theme.palette.scrim.a);
        let confirm = layout
            .children
            .iter()
            .find(|n| n.label == "Confirm")
            .unwrap()
            .bounds;
        let pos = Point::new(confirm.x + 1., confirm.center().y);
        assert!(!click(&mut sheet, pos, c).request_tick);
        assert_eq!(sheet.take_result(), Some(DialogResult::Confirmed));
        let mut theme = c.theme.clone();
        assert!(!sheet.open_animated(&reduced(c, &mut theme)).request_tick);
    });
}

#[test]
fn instant_reveal_and_keyboard_selection_interrupt_motion() {
    matrix(|c| {
        let r = Rect::new(12., 12., 240., 160.);
        let mut view = Scrollable::new(Space::fixed(240., 900.));
        view.layout(r, c);
        view.scroll_to_smooth(Point::new(0., 420.), c);
        tick(&mut view, 90., c);
        assert!(view.scroll_to_rect(Rect::new(0., 0., 20., 20.), 0., c));
        assert!(!tick(&mut view, 16., c).request_tick);
        assert_eq!(view.state().offset_y, 0.);
        let mut list = VirtualList::new(100, |i| i.to_string());
        let focused = UiContext {
            focused: Some(list.id()),
            ..*c
        };
        list.layout(r, &focused);
        list.scroll_to_row_smooth(80, &focused);
        tick(&mut list, 90., &focused);
        let key = Event::KeyDown {
            keypad: false,
            key: Key::End,
            modifiers: Modifiers::default(),
        };
        assert!(!list.handle_event(&key, &focused).request_tick);
        assert_eq!(list.selected_key(), Some(99));
        assert!(!tick(&mut list, 16., &focused).request_tick);
        assert_eq!(list.visible_range().end, 100);
    });
}

#[test]
#[ignore = "manual 2x visual inspection"]
fn render_motion() -> std::io::Result<()> {
    std::fs::create_dir_all(".private/evidence")?;
    for (theme, name) in [
        (Theme::default_dark(), "dark"),
        (Theme::default_light(), "light"),
    ] {
        let ctx = UiContext {
            theme: &theme,
            focused: None,
            compact: false,
            scale_factor: 2.,
            focus_visible: true,
        };
        let mut pixmap = Pixmap::new(920, 520, 2.);
        let mut canvas = pixmap.canvas();
        canvas.clear(theme.palette.bg);
        let mut dialog = Dialog::new("Edit project")
            .with_description("Confirm the new project name.")
            .with_size(DialogSize::Sm);
        let mut sheet =
            Sheet::new("Details", SheetSide::Right).with_body("Members can view this project.");
        let mut prompt = PromptCard::new("Share location?", "Allow access for this session.");
        dialog.open_animated(&ctx);
        sheet.open_animated(&ctx);
        prompt.open_animated(&ctx);
        for (w, v) in [
            (
                &mut dialog as &mut dyn Widget,
                Rect::new(0., 0., 460., 340.),
            ),
            (&mut sheet, Rect::new(460., 0., 460., 340.)),
            (&mut prompt, Rect::new(460., 340., 460., 180.)),
        ] {
            let c = UiContext {
                focused: Some(w.id()),
                ..ctx
            };
            w.layout(v, &c);
            tick(w, 90., &c);
            w.paint(&mut canvas, &c);
        }
        let mut menu = MenuButton::new(
            "Actions",
            [
                MenuItem::action("edit", "Edit"),
                MenuItem::action("share", "Share"),
            ],
        );
        let mut pop = Popover::new(Button::new("More"), Button::new("Copy link"));
        for (w, x) in [(&mut menu as &mut dyn Widget, 24.), (&mut pop, 220.)] {
            let c = UiContext {
                focused: Some(w.id()),
                ..ctx
            };
            let anchor = Rect::new(x, 368., 144., c.control_height());
            w.layout(anchor, &c);
            click(w, anchor.center(), &c);
            tick(w, 72., &c);
            w.paint(&mut canvas, &c);
        }
        png::write_png(format!(".private/evidence/entrances-{name}.png"), &pixmap)?;
    }
    Ok(())
}

#[test]
fn tooltip_interrupted_hover_does_not_hide_keyboard_hint() {
    matrix(|c| {
        if c.compact {
            return;
        }
        let mut tip = Tooltip::new("Details");
        let r = Rect::new(32., 160., 144., c.control_height());
        tip.layout(r, c);
        assert!(
            tip.handle_event(&Event::PointerMove(r.center()), c)
                .request_tick
        );
        assert!(
            !tip.handle_event(&Event::PointerMove(Point::ZERO), c)
                .request_tick
        );
        let focused = UiContext {
            focused: Some(tip.id()),
            ..*c
        };
        let bounds = tip.layout(r, &focused).bounds;
        assert!(tip.is_visible());
        assert!(
            frame(&tip, &focused)
                .pixel(bounds.center().x as u32, bounds.center().y as u32)
                .a
                > 0
        );
    });
}
