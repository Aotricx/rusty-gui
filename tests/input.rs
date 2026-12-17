//! Window input routing and keyboard navigation.
use rusty_gui::input::{
    ActionId, CaptureManager, CursorIcon, FocusManager, FocusableEntry, HitBehavior, HitTestIndex,
    Hitbox, KeyChord, Keymap, dispatch_action_chain,
};
use rusty_gui::{Key, LayerId, Modifiers, Point, Rect, WidgetId};

fn id(n: u64) -> WidgetId {
    WidgetId::from_raw(n)
}

fn hit(n: u64, bounds: Rect) -> Hitbox {
    Hitbox {
        widget: id(n),
        bounds,
        clip: None,
        layer: LayerId::BASE,
        order: 0,
        cursor: CursorIcon::Pointer,
        behavior: HitBehavior::Opaque,
    }
}

#[test]
fn adjacent_controls_and_clips_have_half_open_edges() {
    let mut index = HitTestIndex::new();
    index.insert(hit(2, Rect::new(32., 0., 32., 32.)));
    index.insert(hit(3, Rect::new(0., 32., 32., 32.)));
    index.insert(hit(1, Rect::new(0., 0., 32., 32.)));
    assert_eq!(index.hit_test(Point::ZERO), [id(1)]);
    assert_eq!(index.hit_test(Point::new(32., 0.)), [id(2)]);
    assert_eq!(index.hit_test(Point::new(0., 32.)), [id(3)]);
    assert_eq!(index.top_hit(Point::new(32., 32.)), None);

    index.insert(Hitbox {
        clip: Some(Rect::new(8., 8., 16., 16.)),
        order: 1,
        ..hit(4, Rect::new(0., 0., 32., 32.))
    });
    assert_eq!(index.hit_test(Point::new(8., 8.)), [id(4)]);
    for p in [Point::new(24., 8.), Point::new(8., 24.), Point::ZERO] {
        assert_eq!(index.hit_test(p), [id(1)]);
    }
}

#[test]
fn layer_precedes_order_and_only_translucent_hits_pass_through() {
    let bounds = Rect::new(0., 0., 44., 44.);
    let mut index = HitTestIndex::new();
    for (n, layer, order, behavior) in [
        (1, LayerId::POPOVER, 1, HitBehavior::Translucent),
        (2, LayerId::POPOVER, 0, HitBehavior::Opaque),
        (3, LayerId::MODAL, 0, HitBehavior::Ignore),
        (4, LayerId::BASE, 100, HitBehavior::Opaque),
        (5, LayerId::POPOVER, 1, HitBehavior::Translucent),
    ] {
        index.insert(Hitbox {
            layer,
            order,
            behavior,
            ..hit(n, bounds)
        });
    }
    assert_eq!(index.hit_test(Point::ZERO), [id(5), id(1), id(2)]);
    assert_eq!(index.top_hit(Point::ZERO).map(|h| h.widget), Some(id(5)));
    index.clear();
    assert_eq!(index.top_hit(Point::ZERO), None);
}

#[test]
fn capture_drives_drag_and_cursor_until_blur_or_removal() {
    let mut index = HitTestIndex::new();
    index.insert(Hitbox {
        cursor: CursorIcon::Grabbing,
        ..hit(1, Rect::new(0., 0., 44., 44.))
    });
    index.insert(Hitbox {
        cursor: CursorIcon::Text,
        ..hit(2, Rect::new(44., 0., 44., 44.))
    });
    let text = Point::new(58., 10.);
    let outside = Point::new(-40., -5.);
    let mut capture = CaptureManager::new();
    assert_eq!(index.resolve_cursor(text, None), CursorIcon::Text);
    capture.capture(id(1));
    capture.release(id(2));
    capture.on_widgets_removed(&[id(2)]);
    for pos in [text, outside] {
        assert_eq!(
            capture
                .captured()
                .or_else(|| index.top_hit(pos).map(|h| h.widget)),
            Some(id(1))
        );
        assert_eq!(
            index.resolve_cursor(pos, capture.captured()),
            CursorIcon::Grabbing
        );
    }
    capture.on_window_blur();
    assert_eq!(capture.captured(), None);
    assert_eq!(
        index.resolve_cursor(outside, capture.captured()),
        CursorIcon::Default
    );
    capture.capture(id(2));
    capture.on_widgets_removed(&[id(1), id(2)]);
    assert_eq!(capture.captured(), None);
    capture.capture(id(1));
    capture.capture(id(2));
    capture.release(id(1));
    assert_eq!(capture.captured(), Some(id(2)));
    capture.release(id(2));
    assert_eq!(capture.captured(), None);
    capture.capture(id(1));
    capture.release_all();
    assert_eq!(capture.captured(), None);
}

fn entry(n: u64, enabled: bool, scope: Option<WidgetId>) -> FocusableEntry {
    FocusableEntry {
        id: id(n),
        enabled,
        scope,
    }
}

#[test]
fn tab_wraps_in_both_directions_and_skips_disabled_and_removed_entries() {
    let mut focus = FocusManager::new();
    assert_eq!(focus.tab_next(), None);
    focus.register(entry(1, true, None));
    focus.register(entry(2, false, None));
    focus.register(entry(3, true, None));
    assert_eq!(focus.tab_prev(), Some(id(3)));
    assert_eq!(focus.tab_prev(), Some(id(1)));
    assert!(!focus.focus(id(2)));
    assert_eq!(focus.focused(), Some(id(1)));
    assert_eq!(focus.tab_next(), Some(id(3)));
    assert_eq!(focus.tab_next(), Some(id(1)));
    focus.blur();
    assert_eq!(focus.tab_next(), Some(id(1)));
    focus.on_widgets_removed(&[id(1)]);
    assert_eq!(focus.focused(), None);
    assert!(!focus.focus(id(1)));
    assert_eq!(focus.tab_next(), Some(id(3)));
    focus.register(entry(3, false, None));
    assert_eq!(focus.focused(), None);
    assert_eq!(focus.tab_prev(), None);
}

#[test]
fn nested_scope_traps_explicit_focus_and_restores_each_opener() {
    let mut focus = FocusManager::new();
    focus.register(entry(1, true, None));
    focus.register(entry(2, false, Some(id(10))));
    focus.register(entry(3, true, Some(id(10))));
    focus.register(entry(4, true, Some(id(10))));
    assert!(focus.focus(id(1)));
    focus.push_scope(id(10), focus.focused());
    assert_eq!(focus.focused(), Some(id(3)));
    assert!(!focus.focus(id(1)));
    assert_eq!(focus.tab_prev(), Some(id(4)));
    assert_eq!(focus.tab_next(), Some(id(3)));
    focus.focus(id(4));
    focus.push_scope(id(11), None);
    assert_eq!(focus.tab_next(), None);
    focus.register(entry(5, true, Some(id(11))));
    assert_eq!(focus.focused(), Some(id(5)));
    focus.pop_scope();
    assert_eq!(focus.focused(), Some(id(4)));
    focus.pop_scope();
    assert_eq!(focus.focused(), Some(id(1)));
    assert_eq!(focus.tab_next(), Some(id(1)));
}

#[test]
fn removing_an_opener_prevents_restoring_a_reused_id() {
    let mut focus = FocusManager::new();
    focus.register(entry(1, true, None));
    focus.focus(id(1));
    focus.push_scope(id(10), Some(id(1)));
    focus.register(entry(2, true, Some(id(10))));
    focus.on_widgets_removed(&[id(1)]);
    focus.register(entry(1, true, None));
    focus.pop_scope();
    assert_eq!(focus.focused(), None);
    focus.focus(id(1));
    focus.push_scope(id(10), None);
    focus.on_widgets_removed(&[id(10)]);
    assert_eq!(focus.focused(), Some(id(1)));
}

#[test]
fn contextual_shortcuts_override_global_bindings_with_exact_modifiers() {
    let mut keys = Keymap::new();
    let modifiers = Modifiers {
        ctrl: true,
        ..Modifiers::default()
    };
    let chord = KeyChord {
        key: Key::Character('k'),
        modifiers,
    };
    keys.bind(chord, Some("editor"), ActionId("delete"));
    keys.bind(chord, None, ActionId("search"));
    assert_eq!(
        keys.resolve(chord.key, modifiers, Some("editor")),
        Some(ActionId("delete"))
    );
    assert_eq!(
        keys.resolve(chord.key, modifiers, Some("other")),
        Some(ActionId("search"))
    );
    assert_eq!(
        keys.resolve(chord.key, modifiers, None),
        Some(ActionId("search"))
    );
    keys.bind(chord, Some("editor"), ActionId("link"));
    assert_eq!(
        keys.resolve(chord.key, modifiers, Some("editor")),
        Some(ActionId("link"))
    );
    assert_eq!(
        keys.resolve(chord.key, Modifiers::default(), Some("editor")),
        None
    );
    assert_eq!(keys.resolve(Key::Enter, modifiers, None), None);
}

#[test]
fn actions_bubble_leaf_first_until_handled() {
    let action = ActionId("submit");
    let chain = [id(3), id(2), id(1)];
    let mut visited = vec![];
    assert!(dispatch_action_chain(action, &chain, |widget, received| {
        assert_eq!(received, action);
        visited.push(widget);
        widget == id(2)
    }));
    assert_eq!(visited, [id(3), id(2)]);
    assert!(!dispatch_action_chain(action, &chain, |_, _| false));
    assert!(!dispatch_action_chain(action, &[], |_, _| true));
}

#[test]
fn unchanged_registration_does_not_undo_an_explicit_modal_blur() {
    let mut focus = FocusManager::new();
    let button = entry(1, true, Some(id(10)));
    focus.push_scope(id(10), None);
    focus.register(button);
    assert_eq!(focus.focused(), Some(button.id));
    focus.blur();
    focus.register(button);
    assert_eq!(focus.focused(), None);
    assert_eq!(focus.tab_next(), Some(button.id));
}

#[test]
fn parent_populated_beneath_a_child_modal_takes_initial_focus_only_once() {
    let mut focus = FocusManager::new();
    focus.push_scope(id(10), None);
    focus.push_scope(id(11), None);
    focus.register(entry(1, true, Some(id(10))));
    focus.pop_scope();
    assert_eq!(focus.focused(), Some(id(1)));
    focus.register(entry(2, true, Some(id(10))));
    assert_eq!(focus.focused(), Some(id(1)));
}
