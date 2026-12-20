//! Portable host protocol and real gallery parity.
#[allow(dead_code)]
#[path = "../examples/gallery.rs"]
mod gallery;
use rusty_gui::{platform::portable::PortableHost, *};

#[test]
fn portable_gallery_handles_input_and_sleeps_when_idle() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for (width, compact) in [(390., true), (1200., false)] {
            let gallery = gallery::GalleryApp::new("controls", mode);
            let theme = gallery.active_theme.clone();
            let mut app = PortableHost::new(gallery, theme);
            app.resize(width, 844., 2., compact);
            assert!(app.frame() & 2 != 0);
            assert!(app.host.audit().is_empty(), "{:?}", app.host.audit());
            let bytes = app.data();
            let mut i = 4;
            while i < bytes.len() {
                let word = |n: usize| {
                    u32::from_le_bytes(bytes[i + n * 4..i + n * 4 + 4].try_into().unwrap())
                };
                assert!((1..=6).contains(&word(0)));
                assert!(word(1) >= 96 && word(1) % 4 == 0);
                i += word(1) as usize;
            }
            assert_eq!(i, bytes.len());
            assert_eq!(app.frame() & 6, 0);
            let tree = app.host.accessibility_tree();
            let b = tree
                .find_by_name(if mode == ThemeMode::Dark {
                    "Light mode"
                } else {
                    "Dark mode"
                })
                .unwrap();
            let p = b.bounds.center();
            for k in [2, 3] {
                app.event(k, p.x, p.y, 0., 0., 0);
            }
            assert_ne!(app.host.widget.active_theme.mode, mode);
            app.frame();
            let json = ipc::parse_json(std::str::from_utf8(app.access()).unwrap()).unwrap();
            assert!(json.as_array().unwrap().len() > 10);
            app.buffer(3).copy_from_slice(b"Tab");
            assert_ne!(app.event(7, 0., 0., 0., 0., 0) & 1, 0);
            assert!(app.host.focused.is_some());
            assert!(app.host.audit().is_empty());
        }
    }
}

#[test]
fn keyboard_reveals_the_whole_focused_field_and_restores_scroll_range() {
    let app = gallery::GalleryApp::new("controls", ThemeMode::Light);
    let mut h = PortableHost::new(app, Theme::default_light());
    h.resize(390., 844., 2., true);
    h.frame();
    let r = h
        .host
        .accessibility_tree()
        .find_by_name("Title")
        .unwrap()
        .bounds;
    let p = r.center();
    assert!(p.y < 844.);
    for k in [2, 3] {
        h.event(k, p.x, p.y, 0., 0., 0);
    }
    h.frame();
    assert!(h.caret().is_some());
    h.resize(390., p.y - 42., 2., true);
    h.frame();
    let new = h
        .host
        .accessibility_tree()
        .find_by_name("Title")
        .unwrap()
        .bounds;
    assert!(
        new.bottom() + 4. < h.host.height as f32,
        "{new:?} {:?}",
        h.host.height
    );
    h.resize(390., 844., 2., true);
    h.frame();
    assert!(h.host.audit().is_empty());
}
#[test]
fn resident_images_do_not_cross_the_bridge_on_repaint() {
    use std::sync::Arc;
    let image = Arc::new(scene::ImageData::from_solid(1024, 1024, Color::TRANSPARENT));
    let id = image.texture_id().0 as u32;
    let mut app = PortableHost::new(Image::new(image.clone()), Theme::default_dark());
    app.resize(400., 400., 2., false);
    app.frame();
    let rev = app.access_revision();
    assert!(app.data().len() < 1024);
    assert_eq!(
        app.texture(id).map(|d| d.as_ptr()),
        Some(image.rgba().as_ptr())
    );
    assert!(app.texture(0).is_none());
    app.resize(400., 400., 2., false);
    app.frame();
    assert_eq!(rev, app.access_revision());
}
