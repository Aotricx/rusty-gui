//! The menu of the own account, the photo and the themes.
use super::*;

#[test]
fn the_account_menu_changes_how_others_see_a_person() {
    for compact in [false, true] {
        let (mut host, store) = start("me", Theme::default_dark(), compact);
        assert!(there(&mut host, "ada@example.com"));
        press(&mut host, "Shown to others as");
        press(&mut host, "Look offline");
        let me = store.borrow().people[0].presence;
        assert_eq!(me, app::data::Presence::Offline);
        let still = "Others see you as offline. Messages still arrive.";
        assert!(there(&mut host, still) && store.borrow().online);
        press(&mut host, "Work offline");
        assert!(!store.borrow().online && there(&mut host, "Go online"));
        // With a wider font the last rows lie below the fold.
        let tree = host.accessibility_tree();
        host.dispatch(&Event::Scroll {
            pos: tree.find_by_name("Go online").unwrap().bounds.center(),
            delta_x: 0.,
            delta_y: 2000.,
            modifiers: Modifiers::default(),
        });
        settle(&mut host);
        press(&mut host, "Help");
        assert!(!there(&mut host, "Change photo"), "the menu is gone");
    }
}

#[test]
fn a_photo_is_chosen_removed_and_brought_back() {
    let (mut host, store) = start("photo", Theme::default_light(), false);
    let photo = |store: &app::data::Store| store.borrow().people[0].photo.clone();
    press(&mut host, "Use photo");
    let first = photo(&store).unwrap();
    assert_eq!(first.width(), first.height());
    press(&mut host, "Your account");
    press(&mut host, "Remove photo");
    assert!(photo(&store).is_none());
    host.press_key(Key::Escape);
    settle(&mut host);
    press(&mut host, "Undo");
    assert!(photo(&store).is_some_and(|p| p.rgba() == first.rgba()));
}

#[test]
fn a_theme_is_tried_undone_and_kept_as_a_favorite() {
    let (mut host, store) = start("themes", Theme::default_dark(), true);
    press(&mut host, "Find a theme");
    host.type_text("green");
    settle(&mut host);
    assert!(there(&mut host, "Forest, light") && !there(&mut host, "Rose, light"));
    press(&mut host, "Favorite Forest, light");
    let liked = store.borrow().settings.favorite_themes.clone();
    assert!(liked.contains("forest/light"));
    let mode = |host: &HeadlessHost<Root>| host.widget.theme().map(|t| t.mode);
    press(&mut host, "Forest, light");
    assert_eq!(mode(&host), Some(ThemeMode::Light));
    press(&mut host, "Undo");
    assert_eq!(mode(&host), Some(ThemeMode::Dark));
}
