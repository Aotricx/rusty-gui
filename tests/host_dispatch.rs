//! Host routing is independent of the platform event loop.
use rusty_gui::{
    input::{
        Composition, CursorIcon, committed_text, editing_shortcut, utf8_to_utf16, utf16_to_utf8,
    },
    platform::headless::HeadlessHost,
    *,
};

#[test]
fn options_shortcuts_and_controls() {
    let option = Modifiers {
        alt: true,
        ..Default::default()
    };
    for s in ["ø", "é", "—", "e\u{301}", "😀"] {
        assert_eq!(committed_text(option, s).as_deref(), Some(s));
    }
    for s in ["", "\t\n", "\u{f702}"] {
        assert_eq!(committed_text(option, s), None);
    }
    let cmd = Modifiers {
        meta: true,
        ..Default::default()
    };
    assert_eq!(committed_text(cmd, "x"), None);
    assert_eq!(
        committed_text(
            Modifiers {
                ctrl: true,
                ..option
            },
            "e"
        ),
        None
    );
    for c in "aCvXZ".chars() {
        assert!(editing_shortcut(Key::Character(c), cmd));
    }
    for c in "qwh".chars() {
        assert!(!editing_shortcut(Key::Character(c), cmd));
    }
    assert!(!editing_shortcut(Key::Character('c'), option));
}

#[test]
fn native_ranges_reject_partial_scalars_and_round_trip() {
    let s = "é🎨日e\u{301}";
    assert_eq!(utf16_to_utf8(s, 1..4), Some(2..9));
    assert_eq!(utf8_to_utf16(s, 2..9), Some(1..4));
    for (start, _) in s.char_indices().chain([(s.len(), ' ')]) {
        for end in start..=s.len() {
            if let Some(native) = utf8_to_utf16(s, start..end) {
                assert!(s.get(start..end).is_some());
                assert_eq!(utf16_to_utf8(s, native), Some(start..end));
            }
        }
    }
    assert_eq!(utf16_to_utf8(s, 2..3), None);
    assert_eq!(utf16_to_utf8(s, 0..usize::MAX), None);
    assert_eq!(utf8_to_utf16(s, 3..4), None);
}

#[test]
fn one_commit_per_composition_and_cancel_is_idempotent() {
    let mut ime = Composition::default();
    assert_eq!(ime.insert("ø".into(), None), [Event::TextInput("ø".into())]);
    assert_eq!(
        ime.mark("に".into(), Some(1..1), Some(2..6)),
        [
            Event::Ime(ImeEvent::Start),
            Event::Ime(ImeEvent::Preedit {
                text: "に".into(),
                selection: Some(3..3),
                replacement: Some(2..6)
            })
        ]
    );
    assert_eq!(ime.mark("日本".into(), Some(0..2), None).len(), 1);
    assert_eq!(
        ime.insert("日本".into(), None),
        [
            Event::Ime(ImeEvent::Commit {
                text: "日本".into(),
                replacement: None
            }),
            Event::Ime(ImeEvent::End)
        ]
    );
    assert!(ime.unmark().is_empty());
    assert_eq!(
        ime.insert("é".into(), Some(0..1)),
        [Event::Ime(ImeEvent::Commit {
            text: "é".into(),
            replacement: Some(0..1)
        })]
    );
    ime.mark("中文".into(), None, None);
    assert_eq!(ime.cancel(), [Event::Ime(ImeEvent::Cancel)]);
    assert!(ime.cancel().is_empty());
    ime.mark("文".into(), None, None);
    assert_eq!(
        ime.unmark(),
        [
            Event::Ime(ImeEvent::Commit {
                text: "文".into(),
                replacement: None
            }),
            Event::Ime(ImeEvent::End)
        ]
    );
}

struct Recorder {
    id: WidgetId,
    events: Vec<Event>,
    ticks: u32,
}
impl Widget for Recorder {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, _: Constraints, _: &UiContext) -> Size {
        Size::ZERO
    }
    fn layout(&mut self, b: Rect, _: &UiContext) -> LayoutNode {
        LayoutNode::new(self.id, "Control", WidgetRole::Control, b)
    }
    fn paint(&self, _: &mut Canvas, _: &UiContext) {}
    fn handle_event(&mut self, e: &Event, _: &UiContext) -> EventResponse {
        self.events.push(e.clone());
        match e {
            Event::PointerDown { .. } => EventResponse {
                request_focus: true,
                request_tick: true,
                cursor: Some(CursorIcon::Grabbing),
                ..EventResponse::HANDLED_REPAINT
            },
            Event::Tick { .. } => {
                self.ticks += 1;
                EventResponse {
                    request_tick: self.ticks < 2,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::FocusLost => EventResponse {
                request_tick: true,
                ..Default::default()
            },
            Event::KeyUp { .. } => EventResponse::HANDLED_REPAINT,
            _ => EventResponse::IGNORED,
        }
    }
}
fn host() -> HeadlessHost<Recorder> {
    HeadlessHost::new(
        Recorder {
            id: WidgetId::next(),
            events: vec![],
            ticks: 0,
        },
        Theme::default_dark(),
        240,
        120,
        2.,
        false,
    )
}
#[test]
fn tick_stops_on_idle_release_blur_and_close() {
    let (mut a, mut b) = (host(), host());
    let pos = Point::new(40., 40.);
    let modifiers = Modifiers::default();
    let button = MouseButton::Left;
    let down = Event::PointerDown {
        pos,
        button,
        modifiers,
    };
    assert!(a.step_tick(16.).is_none());
    a.dispatch(&down);
    b.dispatch(&down);
    assert!(a.is_tick_armed());
    assert!(a.step_tick(16.).is_some());
    assert_eq!(a.widget.events.last(), Some(&Event::Tick { dt_ms: 16. }));
    a.step_tick(16.);
    assert!(a.step_tick(16.).is_none());
    a.dispatch(&down);
    a.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    assert!(!a.is_tick_armed());
    a.dispatch(&down);
    assert_eq!(a.captured(), Some(a.widget.id()));
    assert_eq!(a.cursor(), CursorIcon::Grabbing);
    a.dispatch(&Event::FocusLost);
    assert_eq!(
        (a.captured(), a.focused, a.cursor()),
        (None, None, CursorIcon::Default)
    );
    assert!(!a.is_tick_armed());
    assert!(b.is_tick_armed());
    assert_eq!(b.captured(), Some(b.widget.id()));
    a.dispatch(&Event::FocusGained);
    assert_eq!(a.focused, Some(a.widget.id()));
    let key = Key::Character('c');
    assert!(
        !a.dispatch(&Event::KeyDown {
            keypad: false,
            key,
            modifiers
        })
        .handled
    );
    assert!(a.dispatch(&Event::KeyUp { key, modifiers }).handled);
    b.close();
    assert!(b.step_tick(16.).is_none());
    assert!(!b.dispatch(&down).handled);
    assert!(b.captured().is_none());
}

/// Something that moves on its own and takes keys without changing how it looks.
struct Moving {
    id: WidgetId,
    on: bool,
}
impl Widget for Moving {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, _: Constraints, _: &UiContext) -> Size {
        Size::ZERO
    }
    fn layout(&mut self, b: Rect, _: &UiContext) -> LayoutNode {
        LayoutNode::new(self.id, "Moving", WidgetRole::Control, b)
    }
    fn paint(&self, _: &mut Canvas, _: &UiContext) {}
    fn handle_event(&mut self, e: &Event, _: &UiContext) -> EventResponse {
        match e {
            Event::Tick { .. } => EventResponse {
                needs_repaint: true,
                request_tick: self.on,
                ..EventResponse::IGNORED
            },
            Event::KeyDown { .. } => EventResponse {
                handled: true,
                ..EventResponse::IGNORED
            },
            _ => EventResponse::IGNORED,
        }
    }
    fn wants_tick(&self) -> bool {
        self.on
    }
}

#[test]
fn a_key_or_click_that_changes_nothing_does_not_stop_a_running_animation() {
    let widget = Moving {
        id: WidgetId::next(),
        on: true,
    };
    let mut host = HeadlessHost::new(widget, Theme::default_dark(), 240, 120, 2., false);
    host.layout();
    assert!(host.is_tick_armed());
    let modifiers = Modifiers::default();
    host.dispatch(&Event::KeyDown {
        key: Key::Character('c'),
        keypad: false,
        modifiers,
    });
    assert!(host.is_tick_armed(), "after a key");
    host.dispatch(&Event::PointerUp {
        pos: Point::new(40., 40.),
        button: MouseButton::Left,
        modifiers,
    });
    assert!(host.is_tick_armed(), "after a click");
    host.widget.on = false;
    host.step_tick(16.);
    assert!(!host.is_tick_armed(), "when it is done");
}

#[test]
fn blur_clears_real_field_hover_and_ignores_late_pointer_events() {
    let mut host = HeadlessHost::new(TextBox::new(), Theme::default_dark(), 300, 80, 2., false);
    let pos = host.layout().bounds.center();
    let press = Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    };
    host.dispatch(&press);
    assert!(host.widget.is_pressed() && host.widget.is_hovered());
    host.dispatch(&Event::FocusLost);
    assert!(!host.widget.is_pressed() && !host.widget.is_hovered());
    host.dispatch(&press);
    host.dispatch(&Event::FocusGained);
    assert!(!host.widget.is_pressed() && !host.widget.is_hovered());
}

#[test]
fn the_wheel_scrolls_a_window_behind_without_bringing_it_the_focus() {
    let page = widgets::Scrollable::new(Text::new("A line\n".repeat(60)));
    let mut host = HeadlessHost::new(page, Theme::default_dark(), 240, 160, 1., false);
    host.layout();
    host.dispatch(&Event::FocusLost);
    let r = host.dispatch(&Event::Scroll {
        pos: Point::new(50., 50.),
        delta_x: 0.,
        delta_y: 60.,
        modifiers: Modifiers::default(),
    });
    assert!(r.handled && r.needs_repaint);
    assert_eq!(host.focused, None);
    assert!(
        !host
            .dispatch(&Event::PointerMove(Point::new(50., 50.)))
            .handled
    );
}

#[test]
fn losing_focus_cancels_pending_preedit_once() {
    let mut h = host();
    h.dispatch(&Event::Ime(ImeEvent::Start));
    h.dispatch(&Event::FocusLost);
    h.close();
    assert_eq!(
        &h.widget.events[..3],
        &[
            Event::Ime(ImeEvent::Start),
            Event::Ime(ImeEvent::Cancel),
            Event::FocusLost
        ]
    );
}

#[test]
fn textbox_edge_drag_arms_host_tick_and_committed_document_excludes_preedit() {
    let mut host = HeadlessHost::new(
        TextBox::new().with_value("abcdefghijklmnopqrstuvwxyz0123456789"),
        Theme::default_dark(),
        140,
        40,
        2.,
        false,
    );
    let bounds = host.layout().bounds;
    let center = bounds.center();
    host.dispatch(&Event::PointerDown {
        pos: center,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    // Focused collapsed caret arms the blink tick.
    assert!(host.is_tick_armed());
    // Drag past the right edge, where text is hidden -> keeps tick armed for edge-drag auto-scroll.
    host.dispatch(&Event::PointerMove(Point::new(
        bounds.right() + 24.0,
        center.y,
    )));
    assert!(host.is_tick_armed());
    assert!(host.step_tick(16.0).is_some());
    // Releasing with a non-empty selection disarms both edge-drag and caret blink.
    host.dispatch(&Event::PointerUp {
        pos: Point::new(bounds.right() + 24.0, center.y),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    assert!(!host.is_tick_armed());

    // Committed document excludes active IME preedit text.
    let mut editor = rusty_gui::text::EditorState::single_line("hello");
    editor.set_composition("日本", Some(0..6));
    let (doc, sel) = editor.committed_document();
    assert_eq!(doc.as_ref(), "hello");
    assert_eq!(sel, 5..5);
}

#[test]
fn layer_stack_and_button_use_half_open_boundaries() {
    let mut stack = LayerStack::new();
    let id = WidgetId::next();
    let rect = Rect::new(10.0, 20.0, 100.0, 40.0);
    stack.push(LayerEntry {
        id,
        kind: LayerKind::Popover,
        inside_rects: vec![rect],
        dismiss_on_escape: true,
        dismiss_on_outside: true,
    });
    // Top-left corner is inside [x, right) x [y, bottom).
    assert_eq!(stack.handle_pointer_down(Point::new(10.0, 20.0)).0, None);
    // Exact right and bottom boundaries belong outside (half-open).
    assert_eq!(
        stack.handle_pointer_down(Point::new(110.0, 20.0)).0,
        Some(id)
    );
    assert_eq!(
        stack.handle_pointer_down(Point::new(10.0, 60.0)).0,
        Some(id)
    );

    let mut btn = Button::new("Save");
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 2.0,
        compact: false,
        focus_visible: true,
    };
    let b = btn.layout(Rect::new(0.0, 0.0, 80.0, 32.0), &ctx).bounds;
    btn.handle_event(&Event::PointerMove(Point::new(b.x, b.y)), &ctx);
    assert!(btn.is_hovered());
    btn.handle_event(&Event::PointerMove(Point::new(b.right(), b.y)), &ctx);
    assert!(!btn.is_hovered());
}

#[test]
fn pointer_click_hides_focus_ring_on_sparkline_and_textbox_until_tab() {
    let theme = Theme::default_dark();
    let focus_color = theme.palette.focus;
    let has_focus_pixel = |pixmap: &Pixmap, x: f32, y: f32| {
        let px = (x * pixmap.scale_factor).round() as u32;
        let py = (y * pixmap.scale_factor).round() as u32;
        let i = ((py * pixmap.width + px) * 4) as usize;
        let p = &pixmap.data[i..i + 4];
        (p[0] as i16 - focus_color.r as i16).abs() <= 20
            && (p[1] as i16 - focus_color.g as i16).abs() <= 20
            && (p[2] as i16 - focus_color.b as i16).abs() <= 20
    };

    // Clicking a Sparkline scrubs without painting an outer focus ring.
    let mut chart = HeadlessHost::new(
        Sparkline::new(vec![Some(10.0), Some(34.0), Some(20.0), Some(42.0)]),
        theme.clone(),
        300,
        120,
        2.0,
        false,
    );
    let b = chart.layout().bounds;
    chart.dispatch(&Event::PointerDown {
        pos: b.center(),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    assert!(!chart.context().focus_visible);
    let clicked_pix = chart.render();
    assert!(!has_focus_pixel(&clicked_pix, b.center().x, b.y - 3.0));

    // Tabbing turns keyboard focus rings back on.
    chart.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers::default(),
    });
    assert!(chart.context().focus_visible);
    let tabbed_pix = chart.render();
    assert!(has_focus_pixel(&tabbed_pix, b.center().x, b.y - 3.0));

    // Clicking a TextBox paints a crisp active border (no outer double-ring) and blinking caret.
    let mut field = HeadlessHost::new(
        TextBox::new().with_value("Calm"),
        theme,
        300,
        80,
        2.0,
        false,
    );
    let fb = field.layout().bounds;
    field.dispatch(&Event::PointerDown {
        pos: fb.center(),
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    assert!(!field.context().focus_visible);
    assert!(field.widget.is_caret_visible(&field.context()));
    let field_pix = field.render();
    // No floating outer ring at 3px outside top edge on mouse click:
    assert!(!has_focus_pixel(&field_pix, fb.center().x, fb.y - 3.0));
    // Active focus border on the input's own edge IS painted:
    assert!(has_focus_pixel(&field_pix, fb.center().x, fb.y + 0.5));
}
