//! Window lifecycle, resource ownership and message mapping.
use rusty_gui::scene::{ImageData, ImagePrim, SceneBuilder};
use rusty_gui::window::{WindowCommand, WindowRegistry, WindowSettings};
use rusty_gui::{Color, CornerRadii, Rect};
use rusty_gui::{Invalidation, RedrawRequest, Size, Theme, ThemeMode, WidgetId, WindowId};
use std::sync::Arc;

#[test]
fn independent_focus_scale_resize_and_redraw() {
    let mut windows = WindowRegistry::new();
    let a = windows.open(WindowSettings::default());
    let b = windows.open(WindowSettings {
        theme: Theme::default_light(),
        compact: true,
        ..Default::default()
    });
    assert_eq!(windows.len(), 2);
    assert_eq!(windows.ids().collect::<Vec<_>>(), [a, b]);
    let first = WidgetId::next();
    let second = WidgetId::next();
    for (id, focus) in [(a, first), (b, second)] {
        let w = windows
            .get_mut(id)
            .unwrap_or_else(|| panic!("missing entry"));
        assert_eq!(w.invalidation, Invalidation::ALL);
        w.invalidation = Invalidation::NONE;
        w.redraw = RedrawRequest::None;
        w.focus(Some(focus));
        assert_eq!(w.redraw, RedrawRequest::NextFrame);
        assert!(w.invalidation.paint && !w.invalidation.layout);
    }
    let w = windows
        .get_mut(b)
        .unwrap_or_else(|| panic!("missing entry"));
    w.resize(Size::new(400., 300.), 2.);
    assert_eq!(w.viewport.size(), Size::new(400., 300.));
    assert!(w.compact && w.invalidation.layout && w.invalidation.hit_test);
    assert_eq!(w.scale_factor, 2.);
    assert_eq!(w.focused, Some(second));
    assert_eq!(w.theme.mode, ThemeMode::Light);
    let w = windows
        .get_mut(a)
        .unwrap_or_else(|| panic!("missing entry"));
    assert_eq!(w.focused, Some(first));
    assert_eq!(w.theme.mode, ThemeMode::Dark);
    assert_eq!(w.scale_factor, 1.);
    assert!(!w.invalidation.layout);
    w.set_theme(Theme::default_light());
    assert!(w.invalidation.layout);
    assert_eq!(w.theme.mode, ThemeMode::Light);
}

#[test]
fn closing_drops_scene_and_never_reuses_identity() {
    let mut windows = WindowRegistry::new();
    let a = windows.open(WindowSettings::default());
    let b = windows.open(WindowSettings::default());
    let data = Arc::new(ImageData::from_solid(1, 1, Color::rgba(0, 0, 0, 255)));
    let weak = Arc::downgrade(&data);
    let mut scene = SceneBuilder::new();
    scene.image(ImagePrim::new(
        Rect::new(0., 0., 1., 1.),
        CornerRadii::ZERO,
        1.,
        data,
    ));
    windows
        .get_mut(a)
        .unwrap_or_else(|| panic!("missing entry"))
        .scene = Some(scene.finish());
    assert!(weak.upgrade().is_some());
    assert!(windows.close(a));
    assert!(weak.upgrade().is_none());
    assert!(!windows.close(a));
    assert!(windows.get(a).is_none());
    assert!(windows.get(b).is_some());
    assert!(windows.close(b));
    assert!(windows.is_empty());
    assert_ne!(windows.open(WindowSettings::default()), a);
}

#[test]
fn command_map_preserves_targets_and_maps_completion_once() {
    let id = WindowId::next();
    let open = WindowCommand::Open {
        settings: WindowSettings::default(),
        complete: Box::new(|result| result.ok()),
    };
    let WindowCommand::Open { complete, .. } = open.map(|value| value.map(|w| w.0)) else {
        panic!()
    };
    assert_eq!(complete(Ok(id)), Some(id.0));
    assert!(
        matches!(WindowCommand::<()>::SetFullscreen(id,true).map(|_|panic!()),WindowCommand::SetFullscreen(target,true) if target==id)
    );
}
