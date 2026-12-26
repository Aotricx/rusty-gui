//! Input and rendered geometry contracts for first-party controls.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::widgets::*;
use rusty_gui::{
    Constraints, Event, Key, LayerEntry, LayerKind, LayerStack, Modifiers, MouseButton, Point,
    Rect, Size, Theme, UiContext, Widget, WidgetId, audit_tree,
};
use std::{cell::RefCell, rc::Rc};

fn host<W: Widget>(widget: W) -> HeadlessHost<W> {
    let mut host = HeadlessHost::new(widget, Theme::default_dark(), 288, 96, 2., false);
    host.layout();
    host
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
fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}
fn click<W: Widget>(h: &mut HeadlessHost<W>) {
    let pt = h.layout().bounds.center();
    assert!(h.dispatch(&down(pt)).request_focus);
    h.dispatch(&up(pt));
}

#[test]
fn button_activation_requires_release_inside_or_focused_key() {
    let mut h = host(Button::new("Save").with_variant(ButtonVariant::Primary));
    let pt = h.layout().bounds.center();
    assert!(!h.dispatch(&key(Key::Enter)).handled);
    assert!(h.dispatch(&Event::PointerMove(pt)).needs_repaint);
    assert!(h.widget.is_hovered());
    h.dispatch(&down(pt));
    assert!(h.widget.is_pressed());
    assert!(!h.widget.was_clicked());
    h.dispatch(&up(Point::new(0., 0.)));
    assert!(!h.widget.was_clicked());
    click(&mut h);
    assert!(h.widget.was_clicked());
    assert!(!h.widget.was_clicked());
    for k in [Key::Enter, Key::Character(' ')] {
        h.dispatch(&key(k));
        assert!(h.widget.was_clicked());
    }
}

#[test]
fn toggles_resolve_mixed_state_and_radio_never_deselects_itself() {
    let mut check = host(Checkbox::new("All").with_indeterminate(true));
    click(&mut check);
    assert!(check.widget.is_checked() && !check.widget.is_indeterminate());
    let mut switch = host(Switch::new("Live"));
    click(&mut switch);
    assert!(switch.widget.is_checked());
    let mut radio = host(Radio::new("One"));
    click(&mut radio);
    assert!(radio.widget.is_selected());
    for k in [Key::Character(' '), Key::Enter] {
        check.dispatch(&key(k));
        switch.dispatch(&key(k));
        radio.widget.set_selected(false);
        radio.dispatch(&key(k));
        assert_eq!(check.widget.is_checked(), k == Key::Enter);
        assert_eq!(switch.widget.is_checked(), k == Key::Enter);
        assert!(radio.widget.is_selected());
    }
    click(&mut radio);
    assert!(radio.widget.is_selected());
}

#[test]
fn slider_snaps_captures_and_releases_outside_and_progress_is_passive() {
    let mut h = host(Slider::new(5., 25., 5.).with_step(2.));
    let pt = h.layout().bounds.center();
    h.dispatch(&down(pt));
    assert_eq!(h.widget.value(), 15.);
    h.dispatch(&Event::PointerMove(Point::new(-4., -9.)));
    assert_eq!(h.widget.value(), 5.);
    let far = Point::new(500., 500.);
    h.dispatch(&Event::PointerMove(far));
    h.dispatch(&up(far));
    h.dispatch(&Event::PointerMove(pt));
    assert_eq!(h.widget.value(), 25.);
    for (k, val) in [
        (Key::Home, 5.),
        (Key::ArrowRight, 7.),
        (Key::End, 25.),
        (Key::ArrowLeft, 23.),
    ] {
        h.dispatch(&key(k));
        assert_eq!(h.widget.value(), val);
    }
    let mut p = host(ProgressBar::new(45., 25.).with_tone(ProgressTone::Success));
    assert_eq!(p.widget.value(), 25.);
    p.widget.set_value(-20.);
    assert_eq!(p.widget.value(), 0.);
    assert!(!p.dispatch(&down(pt)).handled);
    assert!(!p.layout().interactive);
}

#[test]
fn menu_opens_above_navigates_and_defers_to_top_layer() {
    let stack = Rc::new(RefCell::new(LayerStack::new()));
    let mut menu = PickList::new(["One", "Two", "Three"]).with_layers(stack.clone());
    let viewport = Rect::new(0., 0., 300., 300.);
    menu.set_viewport(viewport);
    let theme = Theme::default_light();
    let ctx = UiContext {
        theme: &theme,
        focused: Some(menu.id()),
        scale_factor: 2.,
        compact: false,
        focus_visible: true,
    };
    let bounds = Rect::new(20., 240., 200., 32.);
    menu.layout(bounds, &ctx);
    menu.handle_event(&key(Key::Enter), &ctx);
    let overlay = menu.overlay_bounds().unwrap_or_default();
    assert!(menu.is_open() && overlay.bottom() <= bounds.y);
    assert_eq!(stack.borrow().top_interactive(), Some(menu.id()));
    assert!(audit_tree(&menu.layout(bounds, &ctx), viewport, false).is_empty());
    let modal = WidgetId::next();
    stack.borrow_mut().push(LayerEntry {
        id: modal,
        kind: LayerKind::Modal,
        inside_rects: vec![],
        dismiss_on_escape: true,
        dismiss_on_outside: true,
    });
    assert!(!menu.handle_event(&key(Key::Escape), &ctx).handled);
    menu.handle_event(&down(Point::new(0., 0.)), &ctx);
    assert!(menu.is_open());
    stack.borrow_mut().remove(modal);
    for k in [
        Key::End,
        Key::Home,
        Key::ArrowDown,
        Key::ArrowDown,
        Key::ArrowUp,
        Key::Enter,
    ] {
        menu.handle_event(&key(k), &ctx);
    }
    assert_eq!(menu.selected(), Some(1));
    assert!(!menu.is_open());
    assert_eq!(stack.borrow().top_interactive(), None);
    for event in [key(Key::Escape), down(Point::new(0., 0.))] {
        menu.handle_event(&down(bounds.center()), &ctx);
        menu.handle_event(&up(bounds.center()), &ctx);
        assert!(menu.is_open());
        menu.handle_event(&event, &ctx);
        assert!(!menu.is_open());
    }
    menu.handle_event(&key(Key::Enter), &ctx);
    let last = Point::new(overlay.center().x, overlay.bottom() - 20.);
    menu.handle_event(&Event::PointerMove(last), &ctx);
    menu.handle_event(&down(last), &ctx);
    menu.handle_event(&up(last), &ctx);
    assert_eq!(menu.selected(), Some(2));
    assert!(!menu.is_open());
}

#[test]
fn editor_drag_word_line_and_clipboard_history() {
    let mut h = host(
        TextEditor::new()
            .with_value("one two\nthree")
            .with_tab_characters(true)
            .with_clipboard(rusty_gui::clipboard::MemoryClipboard::new()),
    );
    let r = h.widget.text_rect();
    let pos = Point::new(r.x + 3., r.y + 5.);
    h.dispatch(&down(Point::new(r.x, r.y)));
    let end = Point::new(r.right(), r.bottom() - 1.);
    h.dispatch(&Event::PointerMove(end));
    h.dispatch(&up(end));
    assert_eq!(h.widget.selected_text(), "one two\nthree");
    for (count, selected) in [(2, "one"), (3, "one two")] {
        h.dispatch(&Event::MultiClick {
            pos,
            button: MouseButton::Left,
            count,
            modifiers: Modifiers::default(),
        });
        h.dispatch(&up(pos));
        assert_eq!(h.widget.selected_text(), selected);
    }
    let cmd = |c, shift| Event::KeyDown {
        keypad: false,
        key: Key::Character(c),
        modifiers: Modifiers {
            ctrl: true,
            shift,
            ..Default::default()
        },
    };
    h.dispatch(&cmd('x', false));
    assert_eq!(h.widget.value(), "\nthree");
    h.dispatch(&cmd('v', false));
    h.dispatch(&key(Key::Enter));
    h.dispatch(&key(Key::Tab));
    assert_eq!(h.widget.value(), "one two\n\t\nthree");
    h.dispatch(&cmd('z', false));
    assert!(!h.widget.value().contains('\t'));
    h.dispatch(&cmd('z', true));
    assert!(h.widget.value().contains('\t'));
    // Otherwise Tab goes on through the form.
    let mut plain = host(TextEditor::new().with_value("words"));
    plain.focused = Some(plain.widget.id());
    assert!(!plain.dispatch(&key(Key::Tab)).handled);
    assert_eq!(plain.widget.value(), "words");
}

#[test]
fn editor_wrapping_wheel_and_page_navigation_survive_relayout() {
    let mut h = host(TextEditor::new().with_value("one two three four ".repeat(60)));
    assert_eq!(h.widget.scroll_y(), 0., "long text opens at its start");
    h.focused = Some(h.widget.id());
    h.render();
    let bottom = h.widget.scroll_y();
    assert!(bottom > 0.);
    h.dispatch(&Event::Scroll {
        pos: h.widget.text_rect().center(),
        delta_x: 0.,
        delta_y: -32.,
        modifiers: Modifiers::default(),
    });
    h.render();
    assert_eq!(h.widget.scroll_y(), bottom - 32.);
    h.dispatch(&key(Key::ArrowUp));
    let one = h.widget.caret();
    h.dispatch(&key(Key::Character('\u{f72c}')));
    assert!(h.widget.caret() < one);
    h.dispatch(&key(Key::Character('\u{f72d}')));
    assert_eq!(h.widget.caret(), one);
    h.dispatch(&key(Key::ArrowDown));
    assert_eq!(h.widget.scroll_y(), bottom);
}

#[test]
fn disabled_widgets_ignore_input_even_if_host_keeps_focus() {
    let theme = Theme::default_dark();
    let widgets: Vec<Box<dyn Widget>> = vec![
        Box::new(Button::new("Save").with_disabled(true)),
        Box::new(Checkbox::new("All").with_disabled(true)),
        Box::new(Switch::new("Live").with_disabled(true)),
        Box::new(Radio::new("A").with_disabled(true)),
        Box::new(Slider::new(0., 1., 0.).with_disabled(true)),
        Box::new(PickList::new(["A"]).with_disabled(true)),
        Box::new(TextEditor::new().with_disabled(true)),
    ];
    for mut w in widgets {
        let ctx = UiContext {
            theme: &theme,
            focused: Some(w.id()),
            scale_factor: 2.,
            compact: false,
            focus_visible: true,
        };
        let r = Rect::new(12., 12., 200., 48.);
        assert!(!w.layout(r, &ctx).interactive);
        for event in [
            down(r.center()),
            up(r.center()),
            key(Key::Enter),
            key(Key::ArrowRight),
            Event::TextInput("x".into()),
        ] {
            assert_eq!(
                w.handle_event(&event, &ctx),
                rusty_gui::EventResponse::IGNORED
            );
        }
    }
}

#[test]
fn measured_widgets_pass_audit_in_both_modes_and_densities() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut widgets: Vec<Box<dyn Widget>> = vec![
                Box::new(Checkbox::new("Mixed").with_indeterminate(true)),
                Box::new(Switch::new("Live").with_checked(true)),
                Box::new(Radio::new("A").with_selected(true)),
                Box::new(Slider::new(0., 100., 35.).with_label("Level")),
                Box::new(ProgressBar::new(20., 50.)),
                Box::new(PickList::new(["First", "Second"])),
                Box::new(
                    TextEditor::new()
                        .with_label("Body")
                        .with_value("first\nsecond"),
                ),
            ];
            for variant in [
                ButtonVariant::Primary,
                ButtonVariant::Secondary,
                ButtonVariant::Ghost,
                ButtonVariant::Danger,
            ] {
                for size in [ButtonSize::Sm, ButtonSize::Md, ButtonSize::Lg] {
                    widgets.push(Box::new(
                        Button::new("Go").with_size(size).with_variant(variant),
                    ));
                }
            }
            let viewport = Rect::new(0., 0., 400., 400.);
            for mut w in widgets {
                let ctx = UiContext {
                    theme: &theme,
                    focused: Some(w.id()),
                    scale_factor: 2.,
                    compact,
                    focus_visible: true,
                };
                let sz = w.measure(Constraints::loose(Size::new(350., 200.)), &ctx);
                let rect = Rect::from_origin_size(Point::new(20., 20.), sz);
                let mut pix = rusty_gui::Pixmap::new(400, 400, 2.);
                for event in [
                    Event::FocusGained,
                    Event::PointerMove(rect.center()),
                    down(rect.center()),
                    up(rect.center()),
                ] {
                    w.layout(rect, &ctx);
                    w.handle_event(&event, &ctx);
                    let node = w.layout(rect, &ctx);
                    let findings = audit_tree(&node, viewport, compact);
                    assert!(findings.is_empty(), "{findings:?}");
                    w.paint(&mut pix.canvas(), &ctx);
                }
            }
        }
    }
}

#[test]
fn slider_keeps_last_partial_step_reachable() {
    let mut h = host(Slider::new(0., 10., 0.).with_label("Level").with_step(3.));
    h.focused = Some(h.widget.id());
    for (key_code, expected) in [
        (Key::End, 10.),
        (Key::ArrowLeft, 9.),
        (Key::ArrowRight, 10.),
    ] {
        h.dispatch(&key(key_code));
        assert_eq!(h.widget.value(), expected);
    }
    h.widget.set_value(9.8);
    assert_eq!(h.widget.value(), 10.);
}

#[test]
fn editor_selects_and_paints_across_line_breaks() {
    let mut h = host(
        TextEditor::new()
            .with_label("Body")
            .with_value("    \n    "),
    );
    h.widget.select_all();
    let r = h.widget.text_rect();
    let pix = h.render();
    let line = rusty_gui::font::line_height(h.theme.type_scale.copy);
    for y in [r.y + line * 0.5, r.y + line * 1.5] {
        assert_eq!(
            pix.pixel(((r.x + 3.) * 2.) as u32, (y * 2.) as u32),
            h.theme.palette.selected
        );
    }
}

#[test]
fn split_workspace_resize_close_and_maximize() {
    use rusty_gui::{input::CursorIcon, layout_engine::Axis, widgets::pane_grid::PaneGrid};
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut grid = PaneGrid::new(Button::new("Left")).with_minimum(Size::new(72., 64.));
            let left = grid.first_pane();
            let right = grid
                .split(left, Axis::Horizontal, Button::new("Right"))
                .unwrap();
            let lower = grid
                .split(right, Axis::Vertical, Button::new("Lower"))
                .unwrap();
            let c = &UiContext {
                theme: &t,
                focused: Some(grid.id()),
                scale_factor: 2.,
                compact,
                focus_visible: true,
            };
            let r = Rect::new(8., 8., 480., 320.);
            let n = grid.layout(r, c);
            let findings = audit_tree(&n, r, compact);
            assert!(findings.is_empty(), "{findings:?}");
            let a = grid.pane_bounds(left).unwrap();
            let p = Point::new(a.right(), a.center().y);
            assert_eq!(
                grid.handle_event(&Event::PointerMove(p), c).cursor,
                Some(CursorIcon::ResizeEW)
            );
            assert!(grid.handle_event(&down(p), c).request_focus);
            grid.handle_event(&Event::PointerMove(Point::ZERO), c);
            grid.handle_event(&up(Point::ZERO), c);
            assert_eq!(grid.pane_bounds(left).unwrap().width, 72.);
            assert!(grid.handle_event(&key(Key::ArrowRight), c).handled);
            assert!(grid.pane_bounds(left).unwrap().width > 72.);
            grid.toggle_maximize(lower);
            grid.layout(r, c);
            assert_eq!(grid.pane_bounds(lower), Some(r));
            assert_eq!(grid.pane_bounds(left), None);
            grid.toggle_maximize(lower);
            assert!(grid.close(right));
            grid.layout(r, c);
            assert_eq!(grid.pane_bounds(lower).unwrap().height, r.height);
            assert!(grid.close(lower));
            assert!(!grid.close(left));
        }
    }
}
#[test]
fn tab_goes_through_the_parts_of_a_pane_and_reaches_what_uses_it() {
    use rusty_gui::{
        layout_engine::Axis,
        widgets::{containers::Column, pane_grid::PaneGrid},
    };
    let theme = Theme::default_dark();
    let names = Column::new().push(TextBox::new()).push(TextBox::new());
    let mut grid = PaneGrid::new(names);
    let left = grid.first_pane();
    let editor = TextEditor::new().with_tab_characters(true);
    let right = grid.split(left, Axis::Horizontal, editor);
    let c = &UiContext {
        theme: &theme,
        focused: Some(grid.id()),
        scale_factor: 2.,
        compact: false,
        focus_visible: true,
    };
    let r = Rect::new(0., 0., 480., 320.);
    grid.layout(r, c);
    let mut press = |ctrl| {
        let tab = Event::KeyDown {
            key: Key::Tab,
            modifiers: Modifiers {
                ctrl,
                ..Modifiers::default()
            },
            keypad: false,
        };
        grid.handle_event(&tab, c);
        grid.layout(r, c);
        let bounds = grid.pane_bounds(right?)?;
        let caret = grid.ime_cursor_rect(c)?;
        Some((caret, bounds.contains(caret.center())))
    };
    let mut carets = (0..8).filter_map(|_| press(false));
    let (first, _) = carets.next().unwrap();
    let (second, _) = carets.next().unwrap();
    let (editor, there) = carets.next().unwrap();
    let (indented, _) = carets.next().unwrap();
    drop(carets);
    assert!(
        second.y > first.y && there,
        "{first:?} {second:?} {editor:?}"
    );
    assert!(indented.x > editor.x, "the editor gets the key");
    assert_eq!(press(true), None, "control and Tab leave it");
}
/// The names that Tab, or Shift+Tab, comes to one after another in a container with columns inside:
/// buttons A to F, of which B to E stand deeper, and two columns without anything to press.
/// In a stack they lie on each other, so each has its own width whatever the font.
fn stops(kind: &str, back: bool) -> String {
    use rusty_gui::layout_engine::Axis;
    let parts: Vec<Box<dyn Widget>> = vec![
        Box::new(Button::new("A wide")),
        Box::new(
            Column::new()
                .push(Button::new("B wide wide"))
                .push(Button::new("C wide wide wide")),
        ),
        Box::new(Column::new().push(Eyebrow::new("Only words"))),
        Box::new(Column::new().push(Row::new().push(Button::new("D wide wide wide wide")))),
        Box::new(Container::new(
            Grid::new(2).push(Button::new("E wide wide wide wide wide")),
        )),
        Box::new(Column::new()),
        Box::new(Button::new("F wide wide wide wide wide wide")),
    ];
    let mut parts = parts.into_iter();
    let whole: Box<dyn Widget> = match kind {
        "Column" => Box::new(parts.fold(Column::new(), Column::push)),
        "Row" => Box::new(parts.fold(Row::new(), Row::push)),
        "Grid" => Box::new(parts.fold(Grid::new(3), Grid::push)),
        "Stack" => Box::new(parts.fold(Stack::new(), Stack::push)),
        _ => {
            let mut grid = PaneGrid::new(parts.next().unwrap());
            let mut last = grid.first_pane();
            for part in parts {
                last = grid.split(last, Axis::Horizontal, part).unwrap();
            }
            Box::new(grid)
        }
    };
    let mut h = HeadlessHost::new(whole, Theme::default_dark(), 1600, 400, 1., false);
    let root = h.layout().id;
    h.focused = Some(root);
    let mut seen = String::new();
    for _ in 0..40 {
        let response = h.dispatch(&Event::KeyDown {
            key: Key::Tab,
            modifiers: Modifiers {
                shift: back,
                ..Modifiers::default()
            },
            keypad: false,
        });
        h.layout();
        if !response.handled {
            // Behind the last one. A website goes on from here.
            break;
        }
        // What shows no focus is told as the container that has the keyboard.
        let tree = h.accessibility_tree();
        let at = tree.focused().expect("a stop");
        match at.label.as_str() {
            "Resize" => {}
            _ if at.id == root => seen.push('?'),
            name => seen.extend(name.chars().next()),
        }
    }
    seen
}
#[test]
fn every_stop_of_tab_shows_where_the_keyboard_is() {
    for kind in ["Column", "Row", "Grid", "Stack", "PaneGrid"] {
        assert_eq!(stops(kind, false), "ABCDEF", "{kind}");
        assert_eq!(stops(kind, true), "FEDCBA", "{kind} backwards");
    }
}
#[test]
fn tab_begins_at_the_start_of_a_column_that_was_used_before() {
    let inside = Column::new().push(Button::new("B")).push(Button::new("C"));
    let page = Column::new().push(Button::new("A")).push(inside);
    let mut h = HeadlessHost::new(page, Theme::default_dark(), 400, 300, 1., false);
    let at = |name: &str, h: &mut HeadlessHost<Column>| {
        let bounds = h.accessibility_tree().find_by_name(name).unwrap().bounds;
        for event in [down(bounds.center()), up(bounds.center())] {
            h.dispatch(&event);
            h.layout();
        }
    };
    h.layout();
    at("C", &mut h);
    at("A", &mut h);
    h.dispatch(&key(Key::Tab));
    h.layout();
    let tree = h.accessibility_tree();
    assert_eq!(tree.focused().map(|n| n.label.as_str()), Some("B"));
}
#[test]
fn an_editor_inside_a_column_gets_no_tab_when_tab_comes_to_it() {
    let mut editor = TextEditor::new();
    editor.set_value("words");
    let page = Column::new()
        .push(Button::new("A"))
        .push(Column::new().push(editor));
    let mut h = HeadlessHost::new(page, Theme::default_dark(), 400, 300, 1., false);
    h.focused = Some(h.layout().id);
    for _ in 0..2 {
        h.dispatch(&key(Key::Tab));
        h.layout();
    }
    let tree = h.accessibility_tree();
    let at = tree.focused().unwrap();
    assert_eq!(at.value, Some(rusty_gui::AccessValue::Text("words".into())));
}
#[test]
fn vertical_slider_and_composition() {
    use rusty_gui::{
        input::CursorIcon,
        widgets::{
            containers::*, mouse_area::*, rule::*, themer::Themer, vertical_slider::VerticalSlider,
        },
    };
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut s = VerticalSlider::new(0., 100., 0.)
                .with_label("Level")
                .with_step(2.);
            let c = &UiContext {
                theme: &t,
                focused: Some(s.id()),
                scale_factor: 2.,
                compact,
                focus_visible: true,
            };
            let r = Rect::new(8., 8., c.control_height(), 200.);
            assert!(audit_tree(&s.layout(r, c), r, compact).is_empty());
            s.handle_event(&down(r.center()), c);
            assert_eq!(s.value(), 50.);
            s.handle_event(&Event::PointerMove(Point::ZERO), c);
            s.handle_event(&up(Point::ZERO), c);
            assert_eq!(s.value(), 100.);
            for (k, v) in [
                (Key::Home, 0.),
                (Key::PageUp, 20.),
                (Key::ArrowUp, 22.),
                (Key::ArrowDown, 20.),
                (Key::End, 100.),
                (Key::PageDown, 80.),
            ] {
                s.handle_event(&key(k), c);
                assert_eq!(s.value(), v);
            }
            s.set_disabled(true);
            assert!(!s.handle_event(&down(r.center()), c).handled);
            let mut area = MouseArea::new(Space::fill()).with_cursor(CursorIcon::Pointer);
            area.layout(r, c);
            assert_eq!(
                area.handle_event(&Event::PointerMove(r.center()), c).cursor,
                Some(CursorIcon::Pointer)
            );
            assert_eq!(area.take_action(), Some(MouseAction::Enter));
            area.handle_event(&Event::PointerMove(Point::ZERO), c);
            assert_eq!(area.take_action(), Some(MouseAction::Exit));
            for button in [MouseButton::Right, MouseButton::Middle, MouseButton::Left] {
                let pos = r.center();
                area.handle_event(
                    &Event::PointerDown {
                        pos,
                        button,
                        modifiers: Default::default(),
                    },
                    c,
                );
                assert_eq!(area.take_action(), Some(MouseAction::Press(button)));
                area.handle_event(
                    &Event::PointerUp {
                        pos,
                        button,
                        modifiers: Default::default(),
                    },
                    c,
                );
                assert_eq!(area.take_action(), Some(MouseAction::Release(button)));
            }
            let mut opaque = Opaque::new(Rule::vertical());
            opaque.layout(r, c);
            assert!(opaque.handle_event(&down(r.center()), c).handled);
            assert!(
                !opaque
                    .handle_event(&down(Point::new(r.right(), r.y)), c)
                    .handled
            );
            let mut hover = Hover::new(Button::new("Hover"));
            hover.layout(r, c);
            hover.handle_event(&Event::PointerMove(r.center()), c);
            assert!(hover.is_hovered());
            let v = Rect::new(0., 0., 400., 200.);
            let mut row = Row::new()
                .push(Themer::new(Button::new("A"), Theme::default_light()))
                .push(Button::new("B"));
            let n = row.layout(v, c);
            assert_eq!(n.children.len(), 2);
            assert_eq!(
                n.children[0].contrast.unwrap().bg,
                Theme::default_light().palette.surface_control
            );
            let mut layouts: Vec<Box<dyn Widget>> = vec![
                Box::new(row),
                Box::new(
                    Column::new()
                        .push(Rule::horizontal())
                        .push(Space::fixed(12., 12.)),
                ),
                Box::new(Container::new(Button::new("One"))),
                Box::new(
                    Stack::new()
                        .push(Button::new("Back"))
                        .push(Button::new("Front")),
                ),
                Box::new(
                    Grid::new(2)
                        .push(Button::new("One"))
                        .push(Button::new("Two")),
                ),
                Box::new(Responsive::new(Button::new("Compact"), Button::new("Wide"))),
            ];
            for widget in &mut layouts {
                let node = widget.layout(v, c);
                let findings = audit_tree(&node, v, compact);
                assert!(findings.is_empty(), "{findings:?}");
            }
        }
    }
}

#[test]
fn tab_leaves_column_after_last_enabled_control() {
    use rusty_gui::widgets::{containers::Column, rule::Rule};
    let mut col = Column::new()
        .push(Rule::horizontal())
        .push(Button::new("Disabled").with_disabled(true))
        .push(Button::new("Action"));
    let t = Theme::default_light();
    let c = &UiContext {
        theme: &t,
        compact: false,
        scale_factor: 2.,
        focused: Some(col.id()),
        focus_visible: true,
    };
    col.layout(Rect::new(8., 8., 280., 220.), c);
    assert!(col.handle_event(&key(Key::Tab), c).handled);
    assert!(col.handle_event(&key(Key::Enter), c).handled);
    assert!(!col.handle_event(&key(Key::Tab), c).handled);
}
#[test]
fn stack_routes_through_decoration_but_not_opaque_cover() {
    use rusty_gui::{
        layout_engine::Sizing,
        widgets::{containers::Stack, mouse_area::Opaque, rule::Space},
    };
    let t = Theme::default_dark();
    let c = &UiContext {
        theme: &t,
        compact: false,
        scale_factor: 2.,
        focused: None,
        focus_visible: true,
    };
    let r = Rect::new(8., 8., 180., 56.);
    for block in [false, true] {
        let stack = Stack::new().push_sized(Button::new("Back"), Sizing::fill());
        let mut stack = if block {
            stack.push_sized(Opaque::new(Space::fill()), Sizing::fill())
        } else {
            stack.push_sized(Space::fill(), Sizing::fill())
        };
        stack.layout(r, c);
        let resp = stack.handle_event(&down(r.center()), c);
        assert!(resp.handled);
        assert_eq!(resp.request_focus, !block);
    }
}
