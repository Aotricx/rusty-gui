//! Recording `Canvas` output into a primitive `Scene` and replaying it with the CPU renderer
//! must reproduce direct pixmap painting byte for byte.
#[path = "../examples/canvas.rs"]
#[allow(dead_code)]
pub mod canvas;
#[path = "../examples/gallery.rs"]
pub mod gallery;

use gallery::GalleryApp;
use rusty_gui::{
    platform::headless::HeadlessHost,
    renderer::{CpuRenderer, CpuSurface, Renderer},
    scene::{Damage, Primitive},
    widgets::data_viz::*,
    *,
};

fn themes() -> [Theme; 2] {
    [Theme::default_dark(), Theme::default_light()]
}

/// Direct painting, record + replay, and record + tiled render must all agree.
fn assert_parity<W: Widget>(name: &str, host: &mut HeadlessHost<W>, tab: bool) {
    if tab {
        host.dispatch(&Event::KeyDown {
            keypad: false,
            key: Key::Tab,
            modifiers: Modifiers::default(),
        });
    }
    let direct = host.render();
    let replayed = host.render_via_scene();
    assert!(
        direct.data == replayed.data,
        "{name}: replay differs from direct painting ({}x{} @{})",
        direct.width,
        direct.height,
        direct.scale_factor
    );
    let scene = host.record_scene();
    let mut surface = CpuSurface::new(host.width, host.height, host.scale_factor);
    let stats = CpuRenderer::with_tile_size(48).render(&mut surface, &scene, &Damage::Full);
    assert!(stats.is_ok(), "{name}: tiled render failed: {stats:?}");
    assert!(
        direct.data == surface.pixmap.data,
        "{name}: tiled render differs from direct painting"
    );
    assert!(
        !scene.commands.is_empty(),
        "{name}: nothing was recorded for a non-empty widget"
    );
    let findings = host.audit();
    assert!(findings.is_empty(), "{name}: probe findings {findings:?}");
}

fn matrix<W: Widget>(name: &str, size: (u32, u32), tab: bool, make: impl Fn() -> W) {
    for theme in themes() {
        for compact in [false, true] {
            for scale in [1., 2.] {
                let mut host =
                    HeadlessHost::new(make(), theme.clone(), size.0, size.1, scale, compact);
                assert_parity(
                    &format!("{name} {:?} compact={compact}", theme.mode),
                    &mut host,
                    tab,
                );
            }
        }
    }
}

#[test]
fn button_records_quads_and_text_not_one_image() {
    let mut host = HeadlessHost::new(
        Button::new("Save changes"),
        Theme::default_dark(),
        240,
        96,
        2.,
        false,
    );
    let scene = host.record_scene();
    let mut quads = 0;
    let mut text = 0;
    for command in &scene.commands {
        match &command.primitive {
            Primitive::Quad(_) => quads += 1,
            Primitive::TextRun(_) => text += 1,
            Primitive::Image(_) => panic!("a button must not record an image"),
            _ => {}
        }
    }
    assert!(quads > 0, "button records its fills");
    assert!(text > 0, "button records its label as a text run");
}

#[test]
fn recording_preserves_clip_structure() {
    let mut host = HeadlessHost::new(
        Scrollable::new(Space::fixed(300., 900.)),
        Theme::default_light(),
        200,
        120,
        1.,
        false,
    );
    let scene = host.record_scene();
    // Scrollable pushes a viewport clip; it must reach the scene clip table.
    assert!(scene.clips.iter().skip(1).any(|c| c.bounds.is_some()));
}

#[test]
fn button_parity() {
    matrix("button", (240, 96), false, || Button::new("Save changes"));
    matrix("button focus-visible", (240, 96), true, || {
        Button::new("Save changes")
    });
}

#[test]
fn focused_textbox_parity() {
    matrix("textbox", (320, 96), true, || {
        TextBox::new()
            .with_label("Name")
            .with_value("Ada Lovelace")
            .with_placeholder("Full name")
    });
}

#[test]
fn card_with_shadow_parity() {
    matrix("card", (360, 200), true, || {
        Card::new()
            .with_title("Survey")
            .with_subtitle("84 observations")
            .with_footer_text("Updated today")
    });
}

#[test]
fn data_viz_parity() {
    matrix("stat tile", (320, 200), false, || {
        StatTile::new("Throughput", "842 / min")
            .with_delta(3.8)
            .with_caption("Last hour")
            .with_sparkline(Sparkline::new(vec![
                Some(1.),
                Some(3.),
                None,
                Some(2.),
                Some(5.),
            ]))
    });
    matrix("heatmap", (320, 200), false, || {
        Heatmap::new(vec![
            vec![None, Some(0.), Some(0.25)],
            vec![Some(0.5), Some(0.75), Some(1.)],
        ])
    });
    matrix("meter", (320, 80), false, || {
        Meter::new(0.6).with_label("CPU")
    });
}

#[test]
fn scrollable_clip_parity() {
    matrix("scrollable", (220, 140), true, || {
        Scrollable::new(Card::new().with_title("Clipped")).with_content_size(Size::new(400., 900.))
    });
}

#[test]
fn vector_canvas_parity() {
    // The cached raster becomes one shared Image primitive; its pixel grid matches the
    // per-row rectangles the pixmap path draws.
    matrix("vector canvas", (1000, 536), false, || {
        graphics::VectorCanvas::new(canvas::Report)
    });
}

#[test]
fn gallery_sections_parity() {
    for section in ["themes", "controls", "surfaces", "data", "overlays"] {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            for compact in [false, true] {
                let app = GalleryApp::new(section, mode);
                let theme = app.active_theme.clone();
                let width = if compact { 390 } else { 1200 };
                let mut host = HeadlessHost::new(app, theme, width, 840, 1., compact)
                    .with_padding(Insets::all(0.));
                assert_parity(
                    &format!("gallery {section} {mode:?} {compact}"),
                    &mut host,
                    false,
                );
            }
        }
    }
}

#[test]
fn cropped_cover_image_keeps_its_mapping() {
    let rgba = (0..64 * 32)
        .flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 8) as u8, 90, 200])
        .collect();
    let data = std::sync::Arc::new(scene::ImageData::new(64, 32, rgba).unwrap());
    matrix("cover image", (200, 160), false, || {
        Image::new(data.clone())
            .with_fit(widgets::image::ContentFit::Cover)
            .with_opacity(0.8)
    });
    let mut host = HeadlessHost::new(
        Image::new(data.clone()).with_fit(widgets::image::ContentFit::Cover),
        Theme::default_dark(),
        200,
        160,
        2.,
        false,
    );
    let scene = host.record_scene();
    assert!(scene.commands.iter().any(|c| matches!(
        &c.primitive,
        Primitive::Image(i) if i.mapping.is_some()
    )));
}

#[test]
fn color_picker_records_gradients_as_images_not_per_pixel_quads() {
    let mut host = HeadlessHost::new(
        ColorPicker::new(Color::rgb(0x2b, 0xb3, 0xa8)),
        Theme::default_dark(),
        420,
        360,
        2.,
        false,
    );
    let first = host.record_scene();
    let images = |s: &rusty_gui::scene::Scene| {
        s.commands
            .iter()
            .filter(|c| matches!(c.primitive, Primitive::Image(_)))
            .count()
    };
    // Shade field + hue bar, each one textured quad (previously ~70k one-pixel quads).
    assert_eq!(images(&first), 2);
    assert!(
        first.commands.len() < 200,
        "picker recorded {} commands",
        first.commands.len()
    );
    // An unchanged picker reuses the cached rasters (same texture identity).
    let second = host.record_scene();
    let ids = |s: &rusty_gui::scene::Scene| {
        s.commands
            .iter()
            .filter_map(|c| match &c.primitive {
                Primitive::Image(i) => Some(std::sync::Arc::as_ptr(&i.data)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&first), ids(&second));
}
