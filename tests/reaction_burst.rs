//! `ReactionBurst`: repeatable, short, harmless to the widget below, still without motion.
mod character_kit;
use character_kit::*;
use rusty_gui::*;

fn message() -> ReactionBurst<Button> {
    ReactionBurst::new(Button::new("The release is out"))
}
const AT: Point = Point { x: 100., y: 100. };

#[test]
fn the_same_seed_repeats_exactly_and_another_differs() {
    let play = |kind, seed| {
        let mut h = host(message(), 200, 200);
        h.layout();
        h.widget.burst(kind, AT, seed);
        run(&mut h, 300.);
        pixels(&mut h)
    };
    for kind in Reaction::ALL {
        assert_eq!(play(kind, 7), play(kind, 7), "{kind:?}");
        assert_ne!(play(kind, 7), play(kind, 8), "{kind:?}");
    }
}

#[test]
fn it_ends_by_itself_and_leaves_nothing() {
    let mut h = host(message(), 200, 200);
    h.layout();
    let before = pixels(&mut h);
    assert!(!h.is_tick_armed());
    h.widget.burst(Reaction::Cheer, AT, 1);
    h.layout();
    assert!(h.is_tick_armed());
    run(&mut h, 200.);
    assert_ne!(before, pixels(&mut h));
    run(&mut h, 800.);
    assert!(!h.widget.is_playing());
    assert!(!h.is_tick_armed());
    assert_eq!(before, pixels(&mut h));
}

#[test]
fn the_child_keeps_its_place_focus_and_events() {
    let mut h = host(message(), 200, 60);
    let plain = h.layout();
    h.widget.burst(Reaction::Love, Point::new(60., 20.), 1);
    assert_eq!(plain.bounds, h.layout().bounds);
    assert_eq!(h.widget.id(), h.widget.child().id());
    let at = node(&mut h, "The release is out").bounds.center();
    assert!(h.dispatch(&down(at)).handled);
    assert!(h.dispatch(&up(at)).handled);
}

#[test]
fn who_reacted_is_announced() {
    let mut h = host(message(), 200, 60);
    h.widget
        .burst_from("Ada\u{202E}", Reaction::Love, Point::new(60., 20.), 1);
    let n = node(&mut h, "Reaction");
    let s = n.semantics.as_ref().expect("semantics");
    assert_eq!(s.live, LivePoliteness::Polite);
    let said = value(&n);
    assert!(said.contains("Ada") && said.contains("Love"), "{said}");
    assert!(!said.contains('\u{202E}'));
}

#[test]
fn reduced_motion_shows_one_still_mark_for_the_same_time() {
    let mut h = still(message(), 200, 200);
    h.layout();
    let before = pixels(&mut h);
    h.widget.burst(Reaction::Done, AT, 1);
    h.layout();
    let mark = pixels(&mut h);
    assert_ne!(before, mark);
    run(&mut h, 500.);
    assert_eq!(mark, pixels(&mut h));
    run(&mut h, 600.);
    assert_eq!(before, pixels(&mut h));
    assert!(!h.is_tick_armed());
}

#[test]
fn many_at_once_and_strange_places_stay_bounded() {
    let mut h = host(message(), 200, 200);
    h.layout();
    for n in 0..500 {
        h.widget.burst(Reaction::ALL[n % 10], AT, n as u64);
    }
    for p in [Point::new(f32::NAN, 1.), Point::new(1e30, -1e30)] {
        h.widget.burst(Reaction::Love, p, 0);
    }
    run(&mut h, 100.);
    h.render();
    run(&mut h, 1_000.);
    assert!(!h.is_tick_armed());
    let mut w = message();
    w.burst(Reaction::Love, AT, 1);
    abuse(w);
}

#[test]
fn audits_pass_everywhere_while_it_plays() {
    audit_everywhere(&[200], 100, || {
        let mut w = message();
        w.burst(Reaction::Cheer, Point::new(60., 20.), 1);
        w
    });
}

#[test]
fn a_reaction_before_the_first_layout_appears_where_it_was_put() {
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: false,
    };
    let inset = |early: bool| {
        let mut w = message();
        if early {
            w.burst(Reaction::Love, AT, 3);
        }
        w.layout(Rect::new(40., 30., 160., 160.), &ctx);
        if !early {
            w.burst(Reaction::Love, AT, 3);
        }
        w.handle_event(&Event::Tick { dt_ms: 300. }, &ctx);
        let mut p = Pixmap::new(240, 240, 1.);
        w.paint(&mut p.canvas(), &ctx);
        p.data
    };
    assert!(inset(true) == inset(false));
}

#[test]
fn the_same_reaction_twice_is_heard_twice() {
    let mut h = host(message(), 200, 200);
    h.layout();
    for _ in 0..2 {
        h.widget.burst_from("", Reaction::Love, AT, 1);
        assert_eq!(
            value(&node(&mut h, "Reaction")),
            format!("Agent: {}", Reaction::Love.label())
        );
        run(&mut h, 1_000.);
        assert_eq!(value(&node(&mut h, "Reaction")), "");
    }
}
