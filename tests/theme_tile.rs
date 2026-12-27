//! Preview a palette without changing the surrounding theme.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{platform::headless::HeadlessHost, *};
#[test]
fn independent_stops_keep_the_theme_and_expose_the_entire_caption() {
    for mut theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            theme.motion.reduced = compact;
            let name = "Midnight sky ".repeat(10);
            let tile = ThemeTile::new("sky", &name, Theme::default_light().palette)
                .with_alternate(Theme::default_dark().palette);
            let mut h =
                HeadlessHost::new(WindowRoot::new(tile), theme.clone(), 320, 212, 1., compact);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.press_key(Key::Tab);
            assert_eq!(h.accessibility_tree().focused().unwrap().label, name);
            h.press_key(Key::Tab);
            let tree = h.accessibility_tree();
            let star = tree.focused().unwrap();
            assert!(star.label.contains("Favorite"));
            h.press_key(Key::Enter);
            assert_eq!(
                h.widget.child.take_action(),
                Some(ThemeTileAction::Favorite("sky".into(), true))
            );
            assert_eq!(h.theme, theme);
            h.widget.child.set_flags(false, true);
            let id = h.accessibility_tree().find_by_name(&name).unwrap().id;
            h.perform_accessibility_action(id, &AccessAction::Press);
            assert_eq!(
                h.widget.child.take_action(),
                Some(ThemeTileAction::Select("sky".into()))
            );
            assert_eq!(h.theme, theme);
        }
    }
}
#[test]
fn tap_and_mouse_have_separate_targets() {
    let mut h = hand::Hand::new(ThemeTile::new("ice", "Ice", Theme::default_light().palette));
    let tree = h.host.accessibility_tree();
    let star = tree.find_by_name("Favorite Ice").unwrap().bounds;
    let tile = tree.find_by_name("Ice").unwrap().bounds;
    assert!(tile.right() < star.x);
    h.tap(star.center());
    assert_eq!(
        h.host.widget.take_action(),
        Some(ThemeTileAction::Favorite("ice".into(), true))
    );
    h.click(Point::new(tile.right(), tile.center().y));
    assert_eq!(h.host.widget.take_action(), None);
    h.click(tile.center());
    assert_eq!(
        h.host.widget.take_action(),
        Some(ThemeTileAction::Select("ice".into()))
    );
    let empty = ThemeTile::new("blank", "", Theme::default_dark().palette);
    assert!(hand::Hand::new(empty).host.audit().is_empty());
}
