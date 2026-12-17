//! Command execution and accessibility snapshots.
use rusty_gui::{window::*, *};
#[test]
fn execute_targets_and_returns_completion() {
    let mut windows = WindowRegistry::new();
    let a = windows.open(WindowSettings::default());
    let b = windows
        .execute(WindowCommand::Open {
            settings: WindowSettings::default(),
            complete: Box::new(|v| v.ok()),
        })
        .ok()
        .flatten()
        .flatten()
        .unwrap_or_else(|| panic!());
    for command in [
        WindowCommand::<()>::SetTitle(b, "Editor".into()),
        WindowCommand::Resize(b, Size::new(240., 180.)),
        WindowCommand::SetFullscreen(b, true),
        WindowCommand::Maximize(b),
        WindowCommand::Minimize(b),
    ] {
        assert!(windows.execute(command).is_ok());
    }
    let w = windows.get(b).unwrap_or_else(|| panic!());
    assert_eq!(w.viewport.size(), Size::new(240., 180.));
    assert_eq!(w.title, "Editor");
    assert!(w.fullscreen && w.maximized && w.minimized);
    assert!(windows.execute(WindowCommand::<()>::Focus(b)).is_ok());
    assert_eq!(windows.active(), Some(b));
    assert!(windows.get(a).is_some_and(|w| !w.fullscreen));
    assert!(
        windows
            .execute(WindowCommand::<()>::RequestRedraw(a))
            .is_ok()
    );
    let shot = WindowCommand::Screenshot(b, Box::new(|image| image.map(|p| (p.width, p.height))));
    assert_eq!(
        windows.execute(shot.map(|r| r.ok())),
        Ok(Some(Some((240, 180))))
    );
    assert!(windows.execute(WindowCommand::<()>::Close(b)).is_ok());
    assert_eq!(windows.active(), None);
    assert_eq!(
        windows.execute(WindowCommand::<()>::Focus(b)),
        Err(WindowError::UnknownWindow(b.0))
    );
    assert_eq!(
        windows.execute(WindowCommand::Screenshot(b, Box::new(|r| r.err()))),
        Ok(Some(Some(WindowError::UnknownWindow(b.0))))
    );
}
#[test]
fn accessibility_preserves_geometry_and_focus() {
    let root = WidgetId::next();
    let field = WidgetId::next();
    let bounds = Rect::new(20., 20., 80., 44.);
    let node = LayoutNode::new(
        root,
        "Form",
        WidgetRole::Container,
        Rect::new(0., 0., 120., 100.),
    )
    .with_children(vec![LayoutNode::new(
        field,
        "Name",
        WidgetRole::Control,
        bounds,
    )]);
    let tree = AccessibilityTree::from_layout(&node, Some(field));
    assert!(!tree.root.focused);
    let child = &tree.root.children[0];
    assert_eq!(
        (child.role, child.bounds, child.label.as_str()),
        (Role::Control, bounds, "Name")
    );
    assert!(child.focused && child.interactive);
}

#[test]
fn capture_uses_backing_pixels_and_scene_background() {
    let mut windows = WindowRegistry::new();
    let id = windows.open(WindowSettings::default());
    let state = windows.get_mut(id).unwrap_or_else(|| panic!());
    let bg = state.theme.palette.surface;
    state.resize(Size::new(50., 20.), 2.);
    state.scene = Some(scene::Scene::empty(bg));
    let image = windows.screenshot(id).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        (image.width, image.height, image.scale_factor),
        (100, 40, 2.)
    );
    assert_eq!(image.pixel(99, 39), bg);
    assert!(
        windows
            .execute(WindowCommand::<()>::Resize(id, Size::new(f32::NAN, 20.)))
            .is_err()
    );
}
