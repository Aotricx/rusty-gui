//! Behavior, interaction, clipping/scroll, and geometry/contrast probe tests for `TextBox`.

use rusty_gui::font::{self, FontWeight};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::{
    Constraints, Event, Insets, Key, LayoutNode, Modifiers, MouseButton, Point, Rect, Size,
    TextBox, TextEditor, Theme, UiContext, Widget, WidgetId, WidgetRole, audit_tree,
    scene::Primitive,
};

fn key_down(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}

fn pointer_down(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

fn pointer_up(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn typing_editing_navigation_and_escape_blur() {
    let mut host = HeadlessHost::new(
        TextBox::new().with_label("name").with_placeholder("Name"),
        Theme::default_dark(),
        320,
        100,
        2.0,
        false,
    );
    let node = host.layout();
    assert_eq!(host.widget.value(), "");
    assert_eq!(host.focused, None);

    // Unfocused TextBox ignores typing and key events.
    let ignored = host.dispatch(&Event::TextInput("ignored".to_string()));
    assert!(!ignored.handled);
    assert_eq!(host.widget.value(), "");

    // Click inside to focus.
    let click_resp = host.dispatch(&pointer_down(node.bounds.center()));
    assert!(click_resp.handled);
    assert!(click_resp.request_focus);
    assert!(host.widget.is_pressed());
    assert_eq!(host.focused, Some(host.widget.id()));
    let up_resp = host.dispatch(&pointer_up(node.bounds.center()));
    assert!(up_resp.handled);
    assert!(!host.widget.is_pressed());

    // Type text (control chars stripped in single-line input).
    let type_resp = host.dispatch(&Event::TextInput("Hello\nWorld".to_string()));
    assert!(type_resp.handled);
    assert!(type_resp.needs_repaint);
    assert_eq!(host.widget.value(), "HelloWorld");
    assert_eq!(host.widget.caret(), 10);

    // ArrowLeft moves caret backward; insert space in the middle.
    for _ in 0..5 {
        assert!(host.dispatch(&key_down(Key::ArrowLeft)).handled);
    }
    assert_eq!(host.widget.caret(), 5);
    host.dispatch(&Event::TextInput(" ".to_string()));
    assert_eq!(host.widget.value(), "Hello World");
    assert_eq!(host.widget.caret(), 6);

    // Backspace deletes character before caret.
    host.dispatch(&key_down(Key::Backspace));
    assert_eq!(host.widget.value(), "HelloWorld");
    assert_eq!(host.widget.caret(), 5);

    // Delete removes character at caret.
    host.dispatch(&key_down(Key::Delete));
    assert_eq!(host.widget.value(), "Helloorld");
    assert_eq!(host.widget.caret(), 5);

    // Home and End jump to start and end.
    host.dispatch(&key_down(Key::Home));
    assert_eq!(host.widget.caret(), 0);
    // ArrowLeft at 0 stays at 0.
    host.dispatch(&key_down(Key::ArrowLeft));
    assert_eq!(host.widget.caret(), 0);

    host.dispatch(&key_down(Key::End));
    assert_eq!(host.widget.caret(), "Helloorld".chars().count());
    // ArrowRight at end stays at end.
    host.dispatch(&key_down(Key::ArrowRight));
    assert_eq!(host.widget.caret(), "Helloorld".chars().count());

    // ArrowLeft then ArrowRight steps cleanly.
    host.dispatch(&key_down(Key::ArrowLeft));
    assert_eq!(host.widget.caret(), 8);
    host.dispatch(&key_down(Key::ArrowRight));
    assert_eq!(host.widget.caret(), 9);

    // Escape releases focus.
    let esc_resp = host.dispatch(&key_down(Key::Escape));
    assert!(esc_resp.handled);
    assert!(esc_resp.release_focus);
    assert_eq!(host.focused, None);

    // Subsequent text input is ignored once blurred.
    let after_blur = host.dispatch(&Event::TextInput("!".to_string()));
    assert!(!after_blur.handled);
    assert_eq!(host.widget.value(), "Helloorld");
}

#[test]
fn pointer_click_focuses_and_places_caret_via_hit_test() {
    let text = "Ada Lovelace";
    let theme = Theme::default_dark();
    let font_size = theme.type_scale.copy;
    let mut host = HeadlessHost::new(TextBox::new().with_value(text), theme, 360, 100, 2.0, false);
    host.layout();

    let text_rect = host.widget.text_rect();
    let target_idx = 4; // Right before 'L'
    let target_x = font::char_x_offset(text, target_idx, font_size, FontWeight::Regular);
    let click_pt = Point::new(text_rect.x + target_x, text_rect.center().y);

    let resp = host.dispatch(&pointer_down(click_pt));
    assert!(resp.handled);
    assert!(resp.request_focus);
    assert_eq!(host.focused, Some(host.widget.id()));
    assert_eq!(host.widget.caret(), target_idx);

    // Clicking past the end places caret at the end.
    let end_pt = Point::new(text_rect.right() - 2.0, text_rect.center().y);
    host.dispatch(&pointer_down(end_pt));
    assert_eq!(host.widget.caret(), text.chars().count());

    // Clicking at the left padding places caret at 0.
    let start_pt = Point::new(host.widget.bounds().x + 2.0, text_rect.center().y);
    host.dispatch(&pointer_down(start_pt));
    assert_eq!(host.widget.caret(), 0);

    // Clicking outside releases focus.
    let outside = Point::new(2.0, 2.0);
    let blur_resp = host.dispatch(&pointer_down(outside));
    assert!(blur_resp.release_focus);
    assert_eq!(host.focused, None);
}

#[test]
fn a_field_with_a_symbol_reads_like_the_search_field() {
    let text_x = |node: &LayoutNode| node.content_bounds.map(|r| r.x);
    let (theme, search) = (Theme::default_dark, rusty_gui::SearchField::new());
    let mut search = HeadlessHost::new(search, theme(), 320, 100, 2.0, false);
    let plain = TextBox::new().with_placeholder("Search");
    let field = plain.with_leading_icon(rusty_gui::IconName::Search);
    let mut field = HeadlessHost::new(field, theme(), 320, 100, 2.0, false);
    let words = text_x(&search.layout().children[0]);
    assert!(words.is_some());
    let node = field.layout();
    assert_eq!(text_x(&node), words);
    // The symbol belongs to the field: a click on it begins to type.
    let symbol = Point::new(node.bounds.x + 20., node.bounds.center().y);
    field.dispatch(&pointer_down(symbol));
    assert_eq!(field.focused, Some(field.widget.id()));
}

#[test]
fn a_field_in_a_shared_frame_keeps_its_room_and_draws_no_edge() {
    let edges = |shared| {
        let field = TextBox::new().with_value("Hello").with_shared_frame(shared);
        let mut host = HeadlessHost::new(field, Theme::default_dark(), 320, 100, 2.0, false);
        let words = host.layout().content_bounds;
        // Everything but the words and the clip around them belongs to the frame.
        let scene = host.record_scene();
        let edges = scene.commands.iter();
        let edges = edges.filter(|c| matches!(c.primitive, Primitive::Quad(_)));
        (words, edges.count())
    };
    let (framed, shared) = (edges(false), edges(true));
    assert_eq!(framed.0, shared.0);
    assert!(framed.1 > 0);
    assert_eq!(shared.1, 0);
}

#[test]
fn a_title_written_in_place_has_the_weight_of_a_title() {
    let title = |weight| {
        let field = TextBox::new().with_value("Quarterly planning");
        let field = field.with_weight(weight);
        let mut host = HeadlessHost::new(field, Theme::default_dark(), 320, 100, 2.0, false);
        let node = host.layout();
        host.dispatch(&pointer_down(node.bounds.center()));
        host.dispatch(&key_down(Key::End));
        let edge = host.widget.ime_cursor_rect(&host.context()).map(|r| r.x);
        edge.expect("the caret stands after the words")
    };
    assert!(title(FontWeight::SemiBold) > title(FontWeight::Regular));
}

#[test]
fn hover_state_tracks_pointer_move() {
    let mut host = HeadlessHost::new(
        TextBox::new().with_placeholder("Hover me"),
        Theme::default_light(),
        320,
        100,
        2.0,
        false,
    );
    let node = host.layout();
    assert!(!host.widget.is_hovered());

    let enter = host.dispatch(&Event::PointerMove(node.bounds.center()));
    assert!(enter.needs_repaint);
    assert!(host.widget.is_hovered());

    let leave = host.dispatch(&Event::PointerMove(Point::new(1.0, 1.0)));
    assert!(leave.needs_repaint);
    assert!(!host.widget.is_hovered());
}

#[test]
fn disabled_state_ignores_pointer_and_keyboard_input() {
    let mut host = HeadlessHost::new(
        TextBox::new().with_value("Locked").with_disabled(true),
        Theme::default_dark(),
        320,
        100,
        2.0,
        false,
    );
    let node = host.layout();
    assert!(host.widget.is_disabled());

    // Pointer move & click are completely ignored.
    let mv = host.dispatch(&Event::PointerMove(node.bounds.center()));
    assert!(!mv.handled);
    assert!(!mv.needs_repaint);
    assert!(!host.widget.is_hovered());

    let click = host.dispatch(&pointer_down(node.bounds.center()));
    assert!(!click.handled);
    assert!(!click.request_focus);
    assert_eq!(host.focused, None);

    // Even if focus were forced externally, disabled widget ignores keyboard & text input.
    host.focused = Some(host.widget.id());
    assert!(!host.dispatch(&Event::TextInput("abc".to_string())).handled);
    assert!(!host.dispatch(&key_down(Key::Backspace)).handled);
    assert!(!host.dispatch(&key_down(Key::ArrowLeft)).handled);
    assert_eq!(host.widget.value(), "Locked");
}

#[test]
fn error_state_is_distinct_and_keeps_editable_behavior() {
    let mut host = HeadlessHost::new(
        TextBox::new().with_value("bad").with_error(true),
        Theme::default_dark(),
        320,
        100,
        2.0,
        false,
    );
    let err_node = host.layout();
    assert!(host.widget.is_error());
    let err_text_rect = host.widget.text_rect();

    // Error state reserves space on the right for the non-color error indicator icon,
    // so its text content box is narrower than a normal TextBox at identical bounds.
    let mut normal_host = HeadlessHost::new(
        TextBox::new().with_value("bad"),
        Theme::default_dark(),
        320,
        100,
        2.0,
        false,
    );
    normal_host.layout();
    assert!(
        err_text_rect.width < normal_host.widget.text_rect().width,
        "error TextBox must reserve trailing space for its error indicator icon"
    );

    // Error TextBox remains interactive and editable.
    host.dispatch(&pointer_down(err_node.bounds.center()));
    assert_eq!(host.focused, Some(host.widget.id()));
    host.dispatch(&key_down(Key::End));
    host.dispatch(&Event::TextInput("_fix".to_string()));
    assert_eq!(host.widget.value(), "bad_fix");

    // Rendering succeeds cleanly without panics and paints pixels inside bounds.
    let pixmap = host.render();
    let cx = (err_node.bounds.center().x * 2.0) as u32;
    let cy = (err_node.bounds.center().y * 2.0) as u32;
    assert_eq!(pixmap.pixel(cx, cy).a, 255);
}

#[test]
fn horizontal_scroll_tracks_caret_and_clips_long_text() {
    let long_text = "https://workspace.example.com/projects/rusty-gui/very/long/single-line/path";
    let mut host = HeadlessHost::new(
        TextBox::new().with_value(long_text),
        Theme::default_dark(),
        220,
        90,
        2.0,
        false,
    );
    // Focusing the field brings the caret at its end into view.
    host.focused = Some(host.widget.id());
    let node = host.layout();
    assert!(
        host.widget.scroll_x() > 0.0,
        "caret at end of long text should scroll horizontally"
    );

    // Jump to Home: scroll_x should return to 0.
    host.dispatch(&key_down(Key::Home));
    assert_eq!(host.widget.caret(), 0);
    assert_eq!(host.widget.scroll_x(), 0.0);

    // Jump back to End: scroll_x should advance again.
    host.dispatch(&key_down(Key::End));
    assert!(host.widget.scroll_x() > 0.0);

    // Render and verify pixels strictly outside the focus ring + bounds remain canvas bg
    // (long text did not bleed outside the textbox borders).
    let pixmap = host.render();
    let right_outside_x = ((node.bounds.right() + 8.0) * 2.0) as u32;
    let mid_y = (node.bounds.center().y * 2.0) as u32;
    assert_eq!(
        pixmap.pixel(right_outside_x, mid_y),
        host.theme.palette.bg,
        "long text must not bleed outside the right edge of TextBox"
    );

    // Clicking inside a scrolled TextBox maps hit-test using scroll_x.
    let scrolled_x = host.widget.scroll_x();
    assert!(scrolled_x > 0.0);
    let left_edge_click = Point::new(
        host.widget.text_rect().x + 4.0,
        host.widget.text_rect().center().y,
    );
    host.dispatch(&pointer_down(left_edge_click));
    assert!(
        host.widget.caret() > 0 && host.widget.caret() < long_text.chars().count(),
        "clicking near left edge while scrolled should place caret at visible scrolled character, got {}",
        host.widget.caret()
    );
}

#[test]
fn utf8_multibyte_editing_never_splits_code_points() {
    let mut host = HeadlessHost::new(
        TextBox::new().with_value("café"),
        Theme::default_dark(),
        320,
        100,
        2.0,
        false,
    );
    host.layout();
    host.focused = Some(host.widget.id());
    assert_eq!(host.widget.caret(), 4);

    host.dispatch(&Event::TextInput(" — naïve".to_string()));
    assert_eq!(host.widget.value(), "café — naïve");

    host.dispatch(&key_down(Key::Backspace));
    assert_eq!(host.widget.value(), "café — naïv");

    host.dispatch(&key_down(Key::ArrowLeft));
    host.dispatch(&key_down(Key::Backspace));
    assert_eq!(host.widget.value(), "café — nav");

    host.dispatch(&key_down(Key::Home));
    host.dispatch(&key_down(Key::ArrowRight));
    host.dispatch(&key_down(Key::ArrowRight));
    host.dispatch(&key_down(Key::ArrowRight));
    host.dispatch(&key_down(Key::Delete));
    assert_eq!(host.widget.value(), "caf — nav");
}

#[test]
fn focus_ring_paints_at_two_pixel_offset_when_focused() {
    let theme = Theme::default_dark();
    let mut host = HeadlessHost::new(
        TextBox::new().with_value("Focus"),
        theme.clone(),
        320,
        100,
        2.0,
        false,
    );
    let node = host.layout();

    // Unfocused: pixel 3px above top border is plain canvas background.
    let unfocused_px = host.render();
    let probe_x = (node.bounds.center().x * 2.0) as u32;
    let ring_y = ((node.bounds.y - theme.focus_offset - theme.focus_width * 0.5) * 2.0) as u32;
    assert_eq!(unfocused_px.pixel(probe_x, ring_y), theme.palette.bg);

    // Focused: pixel at offset + half-width above top border is painted with palette.focus.
    host.focused = Some(host.widget.id());
    let focused_px = host.render();
    assert_eq!(focused_px.pixel(probe_x, ring_y), theme.palette.focus);
}

#[test]
fn probe_audit_passes_across_modes_viewports_and_states() {
    let themes = [Theme::default_dark(), Theme::default_light()];
    let viewports = [
        (false, Rect::new(0.0, 0.0, 420.0, 320.0)),
        (true, Rect::new(0.0, 0.0, 420.0, 420.0)),
    ];

    for theme in &themes {
        for &(compact, viewport) in &viewports {
            let mut idle = TextBox::new()
                .with_label("idle")
                .with_placeholder("Enter value");
            let mut focused = TextBox::new().with_label("focused").with_value("Ada");
            let mut error = TextBox::new()
                .with_label("error")
                .with_value("bad")
                .with_error(true);
            let mut disabled = TextBox::new()
                .with_label("disabled")
                .with_value("Acme")
                .with_disabled(true);

            let focused_id = focused.id();
            let ctx = UiContext {
                theme,
                focused: Some(focused_id),
                scale_factor: 2.0,
                compact,
                focus_visible: true,
            };

            let pad = Insets::all(theme.spacing.s6);
            let inner = viewport.inset(pad);
            let gap = theme.spacing.s3;
            let constraints = Constraints::loose(Size::new(inner.width, inner.height));

            let mut y = inner.y;
            let mut children = Vec::new();
            for widget in [&mut idle, &mut focused, &mut error, &mut disabled] {
                let measured = widget.measure(constraints, &ctx);
                let expected_min_h = if compact {
                    theme.control_heights.touch
                } else {
                    theme.control_heights.md
                };
                assert!(
                    measured.height >= expected_min_h,
                    "measured height {} below expected {} (compact={compact})",
                    measured.height,
                    expected_min_h
                );
                let rect = Rect::new(inner.x, y, inner.width, measured.height);
                children.push(widget.layout(rect, &ctx));
                y += measured.height + gap;
            }

            let root = LayoutNode::new(
                WidgetId::from_raw(999),
                "Form",
                WidgetRole::Container,
                viewport,
            )
            .with_padding(pad)
            .with_children(children);

            let findings = audit_tree(&root, viewport, compact);
            assert!(
                findings.is_empty(),
                "expected zero probe findings for theme={} compact={compact}, got:\n{findings:#?}",
                theme.name
            );
        }
    }
}

fn field(value: &str) -> HeadlessHost<TextBox> {
    let mut h = HeadlessHost::new(
        TextBox::new()
            .with_value(value)
            .with_clipboard(rusty_gui::clipboard::MemoryClipboard::new()),
        Theme::default_dark(),
        320,
        88,
        2.0,
        false,
    );
    h.layout();
    h.focused = Some(h.widget.id());
    h
}

fn modified(key: Key, modifiers: Modifiers) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers,
    }
}

#[test]
fn drag_shift_click_and_multiclick_preserve_anchor() {
    let mut h = field("one two");
    let r = h.widget.text_rect();
    let at = |i| {
        Point::new(
            r.x + font::char_x_offset("one two", i, 13.0, FontWeight::Regular),
            r.center().y,
        )
    };
    h.dispatch(&pointer_down(at(3)));
    h.dispatch(&Event::PointerMove(at(0)));
    assert_eq!(h.widget.selection(), Some((3, 0)));
    assert_eq!(h.widget.selected_text(), "one");
    let pixels = h.render();
    assert_eq!(
        pixels.pixel((r.center().x * 2.) as u32, (r.center().y * 2.) as u32),
        h.theme.palette.surface_sunken
    );
    h.dispatch(&pointer_up(at(0)));
    h.dispatch(&Event::PointerMove(at(7)));
    assert_eq!(h.widget.selected_text(), "one");
    h.dispatch(&Event::PointerDown {
        pos: at(7),
        button: MouseButton::Left,
        modifiers: Modifiers {
            shift: true,
            ..Default::default()
        },
    });
    assert_eq!(h.widget.selected_text(), " two");
    for (count, selected) in [(2, "two"), (3, "one two"), (4, "one two")] {
        h.dispatch(&Event::MultiClick {
            pos: at(5),
            button: MouseButton::Left,
            count,
            modifiers: Modifiers::default(),
        });
        assert_eq!(h.widget.selected_text(), selected);
        h.dispatch(&pointer_up(at(5)));
    }
}

#[test]
fn holding_drag_at_edge_continues_scroll_and_stops_on_release() {
    let mut h = field(&"word ".repeat(60));
    h.dispatch(&key_down(Key::Home));
    let r = h.widget.text_rect();
    let outside = Point::new(r.right() + 30., r.center().y);
    h.dispatch(&pointer_down(Point::new(r.x, r.center().y)));
    assert!(h.dispatch(&Event::PointerMove(outside)).request_tick);
    let initial = h.widget.scroll_x();
    assert!(initial > 0. && !h.widget.selected_text().is_empty());
    let tick = Event::Tick { dt_ms: 16. };
    h.dispatch(&tick);
    assert!(h.widget.scroll_x() > initial);
    assert!(!h.dispatch(&pointer_up(outside)).request_tick);
    let stopped = h.widget.scroll_x();
    h.dispatch(&tick);
    assert_eq!(h.widget.scroll_x(), stopped);
}

#[test]
fn shift_navigation_word_edit_and_grapheme_replacement() {
    let mut h = field("one café");
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    h.dispatch(&modified(Key::ArrowLeft, shift));
    assert_eq!(h.widget.selected_text(), "é");
    assert_eq!(h.widget.caret(), 7);
    h.dispatch(&modified(Key::ArrowRight, shift));
    assert_eq!(h.widget.selection(), None);
    h.dispatch(&modified(Key::ArrowLeft, alt));
    assert_eq!(h.widget.caret(), 4);
    h.dispatch(&modified(Key::Home, shift));
    assert_eq!(h.widget.selected_text(), "one ");
    h.dispatch(&modified(Key::End, shift));
    assert_eq!(h.widget.selected_text(), "café");
    h.widget.clear_selection();
    h.dispatch(&modified(Key::ArrowLeft, Modifiers { shift: true, ..alt }));
    assert_eq!(h.widget.selected_text(), "café");
    h.dispatch(&Event::TextInput("what".into()));
    assert_eq!(h.widget.value(), "one what");
    h.dispatch(&modified(Key::Backspace, alt));
    assert_eq!(h.widget.value(), "one ");
    h.dispatch(&key_down(Key::Home));
    h.dispatch(&modified(Key::ArrowRight, alt));
    assert_eq!(h.widget.caret(), 3);
    for key in [Key::Backspace, Key::Delete] {
        h.widget.select_all();
        h.dispatch(&key_down(key));
        assert_eq!(h.widget.value(), "");
        h.dispatch(&Event::TextInput("e\u{301}".into()));
    }
    h.dispatch(&key_down(Key::Backspace));
    assert_eq!(h.widget.value(), "");
}

#[test]
fn pasted_lines_stay_apart_in_one_line() {
    use rusty_gui::clipboard::{Clipboard, MemoryClipboard};
    let mut lines = MemoryClipboard::new();
    assert!(lines.write_text("Harbor road 4\r\nLisbon\n").is_ok());
    let mut h = field("");
    h.widget = h.widget.with_clipboard(lines);
    h.dispatch(&modified(
        Key::Character('v'),
        Modifiers {
            ctrl: true,
            meta: true,
            ..Default::default()
        },
    ));
    assert_eq!(h.widget.value(), "Harbor road 4 Lisbon");
}

#[test]
fn clipboard_shortcuts_and_history_round_trip() {
    for m in [
        Modifiers {
            meta: true,
            ..Default::default()
        },
        Modifiers {
            ctrl: true,
            ..Default::default()
        },
    ] {
        let mut h = field("café");
        let cmd = |c| modified(Key::Character(c), m);
        h.dispatch(&cmd('a'));
        h.dispatch(&cmd('c'));
        h.dispatch(&key_down(Key::End));
        h.dispatch(&cmd('v'));
        assert_eq!(h.widget.value(), "cafécafé");
        h.dispatch(&cmd('a'));
        h.dispatch(&cmd('x'));
        assert_eq!(h.widget.value(), "");
        h.dispatch(&cmd('z'));
        assert_eq!(h.widget.selected_text(), "cafécafé");
        h.dispatch(&modified(
            Key::Character('Z'),
            Modifiers { shift: true, ..m },
        ));
        assert_eq!(h.widget.value(), "");
        h.dispatch(&cmd('v'));
        assert_eq!(h.widget.value(), "cafécafé");
    }
}

#[test]
fn selection_pixels_and_geometry_in_both_modes_and_densities() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = HeadlessHost::new(
                TextBox::new().with_label("Spaces").with_value("    "),
                theme.clone(),
                320,
                96,
                2.,
                compact,
            );
            h.focused = Some(h.widget.id());
            h.widget.select_all();
            assert!(h.audit().is_empty());
            let r = h.widget.text_rect();
            let pixels = h.render();
            let at = |x: f32| pixels.pixel((x * 2.) as u32, (r.center().y * 2.) as u32);
            assert_eq!(at(r.x + 3.), theme.palette.selected);
            assert_eq!(at(r.x - 3.), theme.palette.surface_sunken);
            assert_eq!(at(r.center().x), theme.palette.surface_sunken);
        }
    }
}

#[test]
fn edge_scroll_keeps_moving_across_wide_glyphs() {
    let mut h = field(&"W".repeat(180));
    h.dispatch(&key_down(Key::Home));
    let r = h.widget.text_rect();
    h.dispatch(&pointer_down(Point::new(r.x, r.center().y)));
    h.dispatch(&Event::PointerMove(Point::new(
        r.right() + 2.,
        r.center().y,
    )));
    let initial = h.widget.scroll_x();
    for _ in 0..30 {
        h.dispatch(&Event::Tick { dt_ms: 16. });
    }
    assert!(h.widget.scroll_x() > initial + 20.);
}

#[test]
fn replacing_a_scrolled_value_refreshes_hit_testing_before_next_layout() {
    let mut h = field(&"old ".repeat(50));
    h.dispatch(&key_down(Key::End));
    assert!(h.widget.scroll_x() > 0.);
    h.widget.set_value("new");
    let r = h.widget.text_rect();
    h.dispatch(&pointer_down(Point::new(r.x, r.center().y)));
    assert_eq!(h.widget.caret(), 0);
}

#[test]
fn failed_clipboard_operations_preserve_selected_text() {
    use rusty_gui::{ClipboardError, clipboard::Clipboard};
    struct Unavailable;
    impl Clipboard for Unavailable {
        fn write_text(&mut self, _: &str) -> Result<(), ClipboardError> {
            Err(ClipboardError::Failed("write".into()))
        }
        fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
            Err(ClipboardError::Failed("read".into()))
        }
    }
    let mut editor = rusty_gui::text::EditorState::single_line("abc");
    editor.set_composition("語", Some(0..3));
    assert!(editor.cut(&mut Unavailable).is_err());
    assert_eq!(editor.selected_text(), "語");
    assert!(editor.composition.is_some());
    assert!(!editor.history.can_undo());
    let mut h = field("keep this");
    h.widget = h.widget.with_clipboard(Unavailable);
    h.widget.select_all();
    for c in ['c', 'x', 'v'] {
        h.dispatch(&modified(
            Key::Character(c),
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        ));
        assert_eq!(h.widget.selected_text(), "keep this");
    }
}

#[test]
fn ime_tracks_candidate_and_restores_selection_on_cancel_and_undo() {
    use rusty_gui::{ImeEvent, SearchField};
    let mut h = field("abc");
    h.widget.set_caret(3);
    assert!(h.dispatch(&Event::Ime(ImeEvent::Start)).handled);
    let preedit = Event::Ime(ImeEvent::Preedit {
        text: "にほん".into(),
        selection: Some(3..3),
        replacement: Some(1..2),
    });
    assert!(h.dispatch(&preedit).handled);
    assert_eq!(h.widget.value(), "aにほんc");
    assert_eq!(h.widget.caret(), 2);
    let r = h.widget.ime_cursor_rect(&h.context()).unwrap();
    assert!(h.widget.text_rect().contains(r.center()));
    assert!(h.dispatch(&key_down(Key::Escape)).handled);
    assert_eq!(h.widget.value(), "abc");
    assert_eq!(h.widget.caret(), 3);
    h.dispatch(&preedit);
    h.dispatch(&Event::Ime(ImeEvent::Commit {
        text: "日本".into(),
        replacement: None,
    }));
    h.dispatch(&Event::Ime(ImeEvent::End));
    assert_eq!(h.widget.value(), "a日本c");
    h.dispatch(&modified(
        Key::Character('z'),
        Modifiers {
            meta: true,
            ..Default::default()
        },
    ));
    assert_eq!(h.widget.value(), "abc");
    assert_eq!(h.widget.caret(), 3);
    h.dispatch(&preedit);
    h.dispatch(&Event::FocusLost);
    assert_eq!(h.widget.value(), "aにほんc");
    let mut s = HeadlessHost::new(
        SearchField::new().with_value("abc"),
        Theme::default_light(),
        300,
        96,
        2.,
        false,
    );
    s.focused = Some(s.widget.id());
    assert!(s.dispatch(&preedit).handled);
    assert!(s.widget.ime_cursor_rect(&s.context()).is_some());
    s.dispatch(&key_down(Key::Escape));
    assert_eq!(s.widget.value(), "abc");
    s.dispatch(&preedit);
    s.dispatch(&Event::Ime(ImeEvent::End));
    assert_eq!(s.widget.value(), "aにほんc");
    assert!(s.widget.take_changed());
}

#[test]
fn editing_commands_and_cursor_are_scoped_to_enabled_fields() {
    use rusty_gui::input::CursorIcon;
    let mut h = field("one two three");
    let pos = h.widget.text_rect().center();
    assert_eq!(
        h.dispatch(&Event::PointerMove(pos)).cursor,
        Some(CursorIcon::Text)
    );
    let meta = Modifiers {
        meta: true,
        ..Default::default()
    };
    h.widget.set_caret(4);
    h.dispatch(&modified(Key::Backspace, meta));
    assert_eq!(h.widget.value(), "two three");
    h.widget.set_caret(3);
    h.dispatch(&modified(Key::Delete, meta));
    assert_eq!(h.widget.value(), "two");
    for alt in [false, true] {
        let m = Modifiers {
            ctrl: !alt,
            alt,
            ..Default::default()
        };
        h.widget.set_value("one two three");
        h.widget.set_caret(4);
        h.dispatch(&modified(Key::Delete, m));
        assert_eq!(h.widget.value(), "one  three");
        h.dispatch(&modified(Key::Backspace, m));
        assert_eq!(h.widget.value(), " three");
    }
    for c in "acvxz".chars() {
        let e = modified(Key::Character(c), meta);
        h.focused = None;
        assert!(!h.dispatch(&e).handled);
        h.focused = Some(h.widget.id());
        h.widget.set_disabled(true);
        assert!(!h.dispatch(&e).handled);
        assert_eq!(
            h.dispatch(&Event::PointerMove(pos)).cursor,
            Some(CursorIcon::NotAllowed)
        );
        h.widget.set_disabled(false);
        assert!(h.dispatch(&e).handled);
    }
}

#[test]
fn multiline_drag_requests_ticks_until_focus_loss() {
    let mut h = HeadlessHost::new(
        rusty_gui::TextEditor::new().with_value("line\n".repeat(80)),
        Theme::default_dark(),
        280,
        150,
        2.,
        false,
    );
    h.layout();
    h.widget.set_caret(0);
    let r = h.widget.text_rect();
    h.dispatch(&pointer_down(r.center()));
    assert!(
        h.dispatch(&Event::PointerMove(Point::new(r.x, r.bottom() + 15.)))
            .request_tick
    );
    assert!(h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
    assert!(!h.dispatch(&Event::FocusLost).request_tick);
    assert!(!h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
}

#[test]
fn focused_caret_blinks_resets_on_input_and_respects_reduced_motion() {
    fn ctx_of(host: &HeadlessHost<TextBox>) -> UiContext<'_> {
        UiContext {
            theme: &host.theme,
            focused: host.focused,
            scale_factor: host.scale_factor,
            compact: host.compact,
            focus_visible: true,
        }
    }
    let mut h = field("hello");
    let center = h.layout().bounds.center();
    let down = h.dispatch(&pointer_down(center));
    assert!(down.request_tick);
    assert!(h.widget.is_caret_visible(&ctx_of(&h)));
    // Holding the mouse button keeps the caret solid; releasing starts the blink cycle.
    let held = h.dispatch(&Event::Tick { dt_ms: 600. });
    assert!(held.request_tick);
    assert!(h.widget.is_caret_visible(&ctx_of(&h)));
    let up = h.dispatch(&pointer_up(center));
    assert!(up.request_tick);
    assert!(h.widget.is_caret_visible(&ctx_of(&h)));

    // Intermediate frame stays visible without unnecessary repaints.
    let mid = h.dispatch(&Event::Tick { dt_ms: 200. });
    assert!(mid.request_tick);
    assert!(!mid.needs_repaint);
    assert!(h.widget.is_caret_visible(&ctx_of(&h)));

    // Crossing the 530ms half-period hides the caret and triggers a repaint.
    let off = h.dispatch(&Event::Tick { dt_ms: 340. });
    assert!(off.request_tick);
    assert!(off.needs_repaint);
    assert!(!h.widget.is_caret_visible(&ctx_of(&h)));

    // Typing resets the blink phase immediately to visible, and KeyUp keeps ticking armed.
    let typed = h.dispatch(&Event::TextInput("!".into()));
    assert!(typed.request_tick);
    assert!(h.widget.is_caret_visible(&ctx_of(&h)));
    let up = h.dispatch(&Event::KeyUp {
        key: Key::Character('!'),
        modifiers: Modifiers::default(),
    });
    assert!(up.request_tick);

    // Full cycle returns to visible again.
    h.dispatch(&Event::Tick { dt_ms: 540. });
    assert!(!h.widget.is_caret_visible(&ctx_of(&h)));
    let back_on = h.dispatch(&Event::Tick { dt_ms: 540. });
    assert!(back_on.needs_repaint);
    assert!(h.widget.is_caret_visible(&ctx_of(&h)));

    // Blur stops blinking immediately.
    let blur = h.dispatch(&Event::FocusLost);
    assert!(!blur.request_tick);

    // Reduced motion keeps the caret solid with zero tick polling.
    let mut reduced = Theme::default_dark();
    reduced.motion.reduced = true;
    let mut rh = HeadlessHost::new(
        TextBox::new().with_value("calm"),
        reduced,
        320,
        48,
        2.,
        false,
    );
    let rcenter = rh.layout().bounds.center();
    let rdown = rh.dispatch(&pointer_down(rcenter));
    assert!(!rdown.request_tick);
    assert!(rh.widget.is_caret_visible(&ctx_of(&rh)));
    rh.dispatch(&Event::Tick { dt_ms: 600. });
    assert!(rh.widget.is_caret_visible(&ctx_of(&rh)));
}

#[test]
fn control_alt_chords_stay_shortcuts() {
    // AltGr typing reaches widgets as text only, so Control+Alt is a real chord.
    let chord = Modifiers {
        ctrl: true,
        alt: true,
        ..Default::default()
    };
    let mut h = field("keep");
    assert!(h.dispatch(&modified(Key::Character('a'), chord)).handled);
    assert_eq!(h.widget.selected_text(), "keep");
}

/// Painted text runs, top to bottom.
fn painted_lines<W: Widget>(host: &mut HeadlessHost<W>) -> Vec<(String, Point)> {
    host.layout();
    (host.record_scene().commands.iter())
        .filter_map(|c| match &c.primitive {
            Primitive::TextRun(run) if !run.text.trim().is_empty() => {
                Some((run.text.clone(), run.origin))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn wrapped_editor_lines_start_at_a_word_and_keep_the_space_editable() {
    let text = "Answer waiting questions while you are away,  then say what was decided and why.";
    let mut wraps = 0;
    for width in (150..400).step_by(11) {
        for compact in [false, true] {
            let editor = TextEditor::new().with_value(text);
            let mut h = HeadlessHost::new(editor, Theme::default_light(), width, 700, 2., compact);
            let lines = painted_lines(&mut h);
            for (line, at) in &lines {
                assert!(!line.starts_with(' '), "{width}: {line:?}");
                assert_eq!(at.x, lines[0].1.x, "{width}: {line:?}");
            }
            // The text itself is untouched, spaces included.
            let whole: String = lines.iter().map(|l| l.0.as_str()).collect();
            assert_eq!(whole, text);
            assert_eq!(h.widget.value(), text);

            let bounds = h.layout().bounds;
            let height = font::line_height(if compact { 16. } else { 14. });
            let first = lines[0].1;
            h.dispatch(&pointer_down(first));
            h.dispatch(&pointer_up(first));
            let mut start = 0;
            for (line, at) in &lines {
                // A press on the start of a line lands before its word, not on the space.
                let press = Point::new(at.x, at.y + height * 0.5);
                h.dispatch(&pointer_down(press));
                h.dispatch(&pointer_up(press));
                assert_eq!(h.widget.caret(), start, "{width}: {line:?}");
                let caret = h.widget.ime_cursor_rect(&h.context()).unwrap();
                assert_eq!((caret.x, caret.y), (at.x, at.y), "{width}: {line:?}");
                start += line.len();
                // A press past the end keeps the caret on this line, after its space.
                let press = Point::new(bounds.right() - 1., press.y);
                h.dispatch(&pointer_down(press));
                h.dispatch(&pointer_up(press));
                assert_eq!(h.widget.caret(), start, "{width}: {line:?}");
                let caret = h.widget.ime_cursor_rect(&h.context()).unwrap();
                assert_eq!(caret.y, at.y, "{width}: {line:?}");
                assert!(caret.right() <= bounds.right(), "{width}: {caret:?}");
            }
            assert_eq!(start, text.len());
            // Moving by character crosses every space once, and a selection holds it.
            h.widget.set_caret(0);
            for i in 1..=text.len() {
                h.dispatch(&key_down(Key::ArrowRight));
                assert_eq!(h.widget.caret(), i);
            }
            if let [(line, _), _, ..] = &lines[..] {
                h.widget.set_caret(line.len());
                h.dispatch(&Event::KeyDown {
                    keypad: false,
                    key: Key::ArrowLeft,
                    modifiers: Modifiers {
                        shift: true,
                        ..Modifiers::default()
                    },
                });
                assert_eq!(h.widget.selected_text(), " ");
                let _ = h.render();
                h.dispatch(&key_down(Key::Backspace));
                assert_eq!(h.widget.value().len(), text.len() - 1);
                wraps += 1;
            }
        }
    }
    assert!(wraps > 30, "the text must wrap: {wraps}");
}

/// A field that only shows a value (a saved command, a prompt in a settings form) starts at its
/// first words. The caret, which begins at the end, comes into view once the field is used.
#[test]
fn a_long_value_shows_its_start_until_the_field_is_focused_or_edited() {
    let long = "first words ".repeat(40);
    for set_later in [false, true] {
        let (mut field, mut area) = (TextBox::new(), TextEditor::new());
        if !set_later {
            field = field.with_value(long.clone());
            area = area.with_value(long.clone());
        }
        let theme = Theme::default_dark;
        let mut h = HeadlessHost::new(field, theme(), 240, 80, 2., false);
        let mut a = HeadlessHost::new(area, theme(), 240, 120, 2., false);
        h.layout();
        a.layout();
        if set_later {
            h.widget.set_value("short");
            h.widget.set_value(long.clone());
            a.widget.set_value(long.clone());
        }
        // Neither a layout nor a resize is use.
        for width in [240, 200] {
            (h.width, a.width) = (width, width);
            h.layout();
            a.layout();
            assert_eq!((h.widget.scroll_x(), a.widget.scroll_y()), (0., 0.));
        }
    }
}

#[test]
fn using_a_long_field_brings_its_caret_into_view() {
    let long = "first words ".repeat(40);
    let host = || {
        let field = TextBox::new().with_value(long.clone());
        HeadlessHost::new(field, Theme::default_dark(), 240, 80, 2., false)
    };
    // Keyboard focus: the caret is at the end.
    let mut h = host();
    h.layout();
    h.focused = Some(h.widget.id());
    h.layout();
    assert!(h.widget.scroll_x() > 0.);
    // An edit made by the application.
    let mut h = host();
    h.layout();
    h.widget.set_caret(long.len());
    assert!(h.widget.scroll_x() > 0.);
    // A press goes to the letter that is drawn there, and the view stays put under it.
    let mut h = host();
    let r = h.layout().bounds;
    h.dispatch(&pointer_down(Point::new(r.x + 40., r.center().y)));
    h.layout();
    assert_eq!(h.widget.scroll_x(), 0.);
    assert!(h.widget.caret() < 10, "{}", h.widget.caret());
}

/// A long hint in a text area wraps like the text it stands for, so none of it is cut off.
#[test]
fn a_long_hint_wraps_in_a_text_area_that_has_room() {
    let hint = "Write the prompt. Use a name in braces for something to fill in each time.";
    let theme = Theme::default_dark();
    let ink = |hint: &str, height: u32| {
        let area = TextEditor::new().with_placeholder(hint);
        let mut h = HeadlessHost::new(area, theme.clone(), 240, height, 2., false);
        h.layout();
        let r = h.widget.text_rect();
        let plain = {
            let mut empty =
                HeadlessHost::new(TextEditor::new(), theme.clone(), 240, height, 2., false);
            empty.layout();
            empty.render()
        };
        let drawn = h.render();
        // The rows of the text area that hold any ink, as lines of text.
        let mut lines = 0;
        let mut inside = false;
        for y in (r.y * 2.) as u32..(r.bottom() * 2.) as u32 {
            let row = ((r.x * 2.) as u32..(r.right() * 2.) as u32)
                .any(|x| drawn.pixel(x, y) != plain.pixel(x, y));
            lines += usize::from(row && !inside);
            inside = row;
        }
        lines
    };
    assert_eq!(ink("Short", 160), 1);
    assert!(ink(hint, 160) >= 3, "{}", ink(hint, 160));
}

/// A screen that draws itself again builds a new field from its data. The person typing must not
/// notice: caret, selection, undo and composition go on.
#[test]
fn a_rebuilt_field_goes_on_where_the_earlier_one_was() {
    fn host(field: TextBox) -> HeadlessHost<TextBox> {
        HeadlessHost::new(field, Theme::default_dark(), 220, 60, 2., false)
    }
    let long = "a long text that does not fit into this narrow field";
    let mut first = host(TextBox::new().with_value(long));
    let at = first.layout().bounds.center();
    first.dispatch(&pointer_down(at));
    first.dispatch(&pointer_up(at));
    first.dispatch(&key_down(Key::End));
    first.dispatch(&key_down(Key::ArrowLeft));
    first.dispatch(&Event::TextInput("X".into()));
    first.layout();
    let text = first.widget.value().to_string();
    let (caret, scroll) = (first.widget.caret(), first.widget.scroll_x());
    assert_eq!(caret, long.chars().count());
    assert!(scroll > 0.);

    let mut next = TextBox::new()
        .with_value(&text)
        .with_placeholder("New hint");
    assert!(next.resume_from(&first.widget));
    let mut second = host(next);
    second.focused = first.focused;
    second.layout();
    assert_eq!(second.widget.id(), first.widget.id());
    assert_eq!(second.widget.placeholder(), "New hint");
    assert_eq!(second.widget.caret(), caret);
    assert!((second.widget.scroll_x() - scroll).abs() < 0.5);
    second.dispatch(&Event::TextInput("Y".into()));
    assert!(
        second.widget.value().ends_with("XYd"),
        "{}",
        second.widget.value()
    );
    let undo = Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Modifiers::default()
    };
    for _ in 0..2 {
        second.dispatch(&Event::KeyDown {
            key: Key::Character('z'),
            keypad: false,
            modifiers: undo,
        });
    }
    assert_eq!(
        second.widget.value(),
        long,
        "undo reaches back past the rebuild"
    );

    // The owner put something else there: its text wins, the caret stays close.
    let mut changed = TextBox::new().with_value("short");
    assert!(!changed.resume_from(&second.widget));
    assert_eq!((changed.value(), changed.caret()), ("short", 5));
}

#[test]
fn a_rebuilt_field_keeps_its_selection_and_open_composition() {
    use rusty_gui::ImeEvent;
    let mut first = TextEditor::new().with_value("one two");
    first.select_all();
    let mut next = TextEditor::new().with_value("one two");
    assert!(next.resume_from(&first));
    assert_eq!(next.selected_text(), "one two");

    let mut host = HeadlessHost::new(first, Theme::default_dark(), 220, 90, 2., false);
    let at = host.layout().bounds.center();
    host.dispatch(&pointer_down(at));
    host.dispatch(&pointer_up(at));
    host.dispatch(&Event::Ime(ImeEvent::Start));
    host.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "ni".into(),
        selection: Some(2..2),
        replacement: None,
    }));
    let mut next = TextEditor::new().with_value(host.widget.value());
    assert!(next.resume_from(&host.widget));
    assert!(next.composition().is_some());
}

#[test]
fn enter_in_a_field_can_send_the_form() {
    let mut host = HeadlessHost::new(TextBox::new(), Theme::default_dark(), 320, 80, 1., false);
    host.dispatch(&key_down(Key::Enter));
    assert!(!host.widget.was_submitted(), "the field had no keyboard");
    let middle = host.layout().bounds.center();
    host.dispatch(&pointer_down(middle));
    host.dispatch(&pointer_up(middle));
    host.dispatch(&Event::TextInput("Ada".into()));
    assert!(!host.widget.was_submitted());
    host.dispatch(&key_down(Key::Enter));
    assert!(host.widget.was_submitted());
    assert!(!host.widget.was_submitted(), "once");
    assert_eq!(host.widget.value(), "Ada");
}

#[test]
fn formatting_one_word_preserves_direction_through_undo_and_redo() {
    use rusty_gui::{AccessAction, PointerInfo, PointerKind};
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let mut h = HeadlessHost::new(
                TextEditor::new().with_label("Draft"),
                theme.clone(),
                320,
                220,
                2.,
                compact,
            );
            let pos = h.layout().bounds.center();
            let kind = if compact {
                PointerKind::Touch
            } else {
                PointerKind::Mouse
            };
            h.dispatch_pointer(&pointer_down(pos), PointerInfo::new(1, kind));
            h.dispatch_pointer(&pointer_up(pos), PointerInfo::new(2, kind));
            h.type_text("café");
            h.widget.select_bytes(5, 0).unwrap();
            h.widget.replace_bytes(0..5, "**café**", (7, 2)).unwrap();
            assert_eq!(h.widget.selected_text(), "café");
            assert_eq!(h.widget.caret(), 2);
            let tree = h.accessibility_tree();
            let field = tree.find_by_name("Draft").unwrap();
            assert_eq!(field.text_selection, Some(2..7));
            assert!(h.audit().is_empty());
            let history = |shift| Event::KeyDown {
                key: Key::Character('z'),
                keypad: false,
                modifiers: Modifiers {
                    ctrl: true,
                    shift,
                    ..Default::default()
                },
            };
            h.dispatch(&history(false));
            assert_eq!(h.widget.value(), "café");
            assert_eq!(h.widget.selection(), Some((5, 0)));
            h.dispatch(&history(true));
            assert_eq!(h.widget.selection(), Some((7, 2)));
            assert_eq!(h.widget.value(), "**café**");
            assert!(
                h.perform_accessibility_action(
                    field.id,
                    &AccessAction::SetSelectedText("tea".into())
                )
                .handled
            );
            assert_eq!(h.widget.value(), "**tea**");
            assert!(!h.widget.was_submitted());
        }
    }
}

#[test]
fn replacement_rejects_bad_ranges_and_preedit_without_partial_changes() {
    use rusty_gui::{EditError, ImeEvent};
    let mut h = HeadlessHost::new(
        TextBox::new().with_value("é🙌"),
        Theme::default_dark(),
        320,
        110,
        2.,
        false,
    );
    h.layout();
    h.focused = Some(h.widget.id());
    h.widget.select_bytes(6, 2).unwrap();
    for (range, text, sel) in [
        (1..2, "a", (1, 1)),
        (0..2, "é", (1, 1)),
        (0..2, "e", (6, 6)),
        (0..6, "\n", (0, 0)),
        (0..6, "e\u{301}", (1, 1)),
    ] {
        assert!(h.widget.replace_bytes(range, text, sel).is_err());
        assert_eq!(h.widget.selection(), Some((6, 2)));
        assert_eq!(h.widget.value(), "é🙌");
    }
    h.widget.set_disabled(true);
    assert_eq!(h.widget.select_bytes(0, 0), Err(EditError::Disabled));
    h.widget.set_disabled(false);
    h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "仮".into(),
        selection: None,
        replacement: None,
    }));
    assert_eq!(
        h.widget.replace_bytes(0..0, "!", (1, 1)),
        Err(EditError::Composing)
    );
    h.dispatch(&Event::Ime(ImeEvent::Cancel));
    h.widget.replace_bytes(0..2, "Ada", (3, 3)).unwrap();
    assert_eq!(h.widget.value(), "Ada🙌");
    assert_eq!(h.widget.caret(), 3);
    assert!(!h.widget.was_submitted());
}

#[test]
fn replacing_at_the_end_reveals_the_new_caret() {
    let mut h = HeadlessHost::new(TextEditor::new(), Theme::default_dark(), 320, 160, 2., true);
    h.layout();
    let lines = "line\n".repeat(100_000);
    let end = lines.len();
    h.widget.replace_bytes(0..0, &lines, (end, end)).unwrap();
    assert!(h.widget.scroll_y() > 0.);
    h.widget.select_bytes(0, 0).unwrap();
    assert_eq!(h.widget.scroll_y(), 0.);
}

/// The list of results below a search field is walked while the person goes on typing.
#[test]
fn a_search_field_hands_up_down_and_enter_to_its_results() {
    use rusty_gui::{ImeEvent, SearchField};
    let field = SearchField::new().with_results(true).with_value("lake");
    let id = field.id();
    let mut h = HeadlessHost::new(field, Theme::default_dark(), 300, 60, 1., false);
    h.layout();
    h.dispatch(&key_down(Key::ArrowDown));
    assert_eq!(h.widget.take_key(), None, "the keyboard is elsewhere");
    h.focused = Some(id);
    for key in [Key::ArrowDown, Key::ArrowUp, Key::Enter] {
        assert!(h.dispatch(&key_down(key)).handled);
        assert_eq!(h.widget.take_key(), Some(key));
        assert_eq!(h.widget.take_key(), None, "{key:?} counts once");
    }
    h.dispatch(&key_down(Key::ArrowDown));
    h.dispatch(&Event::TextInput("s".into()));
    assert_eq!(h.widget.take_key(), None, "a key nobody took is gone");
    assert_eq!(h.widget.value(), "lakes", "the caret stayed at the end");
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    h.dispatch(&modified(Key::ArrowUp, shift));
    assert_eq!(h.widget.take_key(), None);
    h.dispatch(&Event::Ime(ImeEvent::Start));
    h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "みず".into(),
        selection: Some(2..2),
        replacement: None,
    }));
    h.dispatch(&key_down(Key::Enter));
    assert_eq!(h.widget.take_key(), None, "Enter ends the word");
}

#[test]
fn undo_buttons_share_the_keyboard_history() {
    use rusty_gui::prelude::{Button, Column, WindowRoot, shared};
    let note = shared(TextEditor::new().with_label("Note").with_value("Tea"));
    let undo = shared(Button::new("Undo"));
    let page = Column::new().push(note.clone()).push(undo.clone());
    let field = note.clone();
    let root = WindowRoot::new(page).on_event(move |root, _| {
        if undo.borrow_mut().was_clicked() {
            assert!(field.borrow_mut().undo());
            root.focus(field.borrow().id());
        }
    });
    let mut host = HeadlessHost::new(root, Theme::default_dark(), 390, 600, 2., true);
    host.click_on("Note").unwrap();
    host.press_keys("secondary-a").unwrap();
    host.type_text("é");
    assert!(note.borrow().can_undo());
    host.click_on("Undo").unwrap();
    assert_eq!(note.borrow().value(), "Tea");
    assert_eq!(note.borrow().selected_text(), "Tea");
    host.press_keys("secondary-shift-z").unwrap();
    assert_eq!(note.borrow().value(), "é");
    host.press_keys("secondary-z").unwrap();
    assert!(note.borrow().can_redo());
    note.borrow_mut().set_disabled(true);
    assert!(!note.borrow_mut().redo());
    note.borrow_mut().set_disabled(false);
    assert!(note.borrow_mut().redo());
    assert_eq!(note.borrow().value(), "é");
}
