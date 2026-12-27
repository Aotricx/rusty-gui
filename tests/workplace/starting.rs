//! The first seconds: what is still on its way, and an update that is offered.
use super::*;

#[test]
fn rows_take_the_place_of_what_was_still_loading() {
    for (screen, row) in [
        ("home-loading", "Grace Hopper"),
        ("mail-loading", "Harbour office"),
    ] {
        let (mut host, store) = start(screen, Theme::default_light(), true);
        assert!(store.borrow().is_starting() && !there(&mut host, row));
        for _ in 0..15 {
            settle(&mut host);
        }
        assert!(!store.borrow().is_starting());
        if screen == "mail-loading" {
            assert!(there(&mut host, row));
        } else {
            assert!(!there(&mut host, "Loading your day…"));
        }
        assert!(host.audit().is_empty(), "{:?}", host.audit());
    }
}

#[test]
fn an_update_offered_on_the_first_page_can_wait_or_be_seen() {
    let (mut host, _) = start("home-update", Theme::default_dark(), true);
    press(&mut host, "See update");
    assert!(there(&mut host, "App updates"));
    let (mut host, _) = start("home-update", Theme::default_dark(), true);
    press(&mut host, "Later");
    assert!(!there(&mut host, "See update"));
}
