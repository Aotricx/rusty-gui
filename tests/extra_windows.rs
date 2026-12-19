//! Panel and second-window behaviour independent of the native host.
use rusty_gui::window::{
    PanelStyle, WindowAction, WindowCommand, WindowCommandExecutor, WindowKind, WindowRegistry,
    WindowSettings,
};
use rusty_gui::{Point, WindowId};

fn panel(position: Point) -> WindowSettings {
    WindowSettings {
        kind: WindowKind::Panel(PanelStyle::overlay()),
        position: Some(position),
        ..Default::default()
    }
}

#[test]
fn settings_default_to_a_normal_centered_window() {
    let s = WindowSettings::default();
    assert_eq!(s.kind, WindowKind::Normal);
    assert_eq!((s.position, s.id), (None, None));
    let p = PanelStyle::overlay();
    assert!(p.click_through && !p.focusable && p.all_spaces && !p.shadow);
}

#[test]
fn a_reserved_id_becomes_the_window_identity() {
    let mut windows = WindowRegistry::new();
    let reserved = WindowId::next();
    let id = windows.open(WindowSettings {
        id: Some(reserved),
        ..Default::default()
    });
    assert_eq!(id, reserved);
    assert!(windows.get(reserved).is_some());
}

#[test]
fn panels_and_normal_windows_coexist_with_independent_state() {
    let mut windows = WindowRegistry::new();
    let main = windows.open(WindowSettings::default());
    let mini = windows.open(WindowSettings {
        position: Some(Point::new(560., 140.)),
        ..Default::default()
    });
    let shelf = windows.open(panel(Point::new(10., 20.)));
    assert_eq!(windows.len(), 3);
    assert_eq!(
        windows.get(mini).and_then(|w| w.position),
        Some(Point::new(560., 140.))
    );
    assert!(matches!(
        windows.get(shelf).map(|w| w.kind),
        Some(WindowKind::Panel(_))
    ));
    assert_eq!(windows.get(main).map(|w| w.kind), Some(WindowKind::Normal));

    // Commands route by id: moving or closing one never touches the others.
    assert!(
        windows
            .execute::<()>(WindowCommand::MoveTo(shelf, Point::new(300., 400.)))
            .is_ok()
    );
    assert_eq!(
        windows.get(shelf).and_then(|w| w.position),
        Some(Point::new(300., 400.))
    );
    assert_eq!(
        windows.get(mini).and_then(|w| w.position),
        Some(Point::new(560., 140.))
    );
    assert!(windows.execute::<()>(WindowCommand::Close(mini)).is_ok());
    assert_eq!(windows.ids().collect::<Vec<_>>(), [main, shelf]);
}

#[test]
fn click_through_toggles_on_panels_only() {
    let mut windows = WindowRegistry::new();
    let normal = windows.open(WindowSettings::default());
    let shelf = windows.open(panel(Point::new(0., 0.)));
    assert!(
        windows
            .apply(shelf, WindowAction::SetClickThrough(false))
            .is_ok()
    );
    let Some(WindowKind::Panel(style)) = windows.get(shelf).map(|w| w.kind) else {
        panic!("the shelf stays a panel");
    };
    assert!(!style.click_through);
    assert!(
        windows
            .apply(shelf, WindowAction::SetClickThrough(true))
            .is_ok()
    );
    assert!(
        windows
            .apply(normal, WindowAction::SetClickThrough(true))
            .is_err()
    );
    assert_eq!(
        windows.get(normal).map(|w| w.kind),
        Some(WindowKind::Normal)
    );
}

#[test]
fn unknown_windows_are_rejected() {
    let mut windows = WindowRegistry::new();
    let gone = WindowId::next();
    assert!(
        windows
            .apply(gone, WindowAction::MoveTo(Point::ZERO))
            .is_err()
    );
    assert!(
        windows
            .apply(gone, WindowAction::SetClickThrough(true))
            .is_err()
    );
}
