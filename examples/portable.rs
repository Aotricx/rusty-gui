//! One application entry point shared by WebAssembly, UIKit and Android.
#[allow(dead_code)]
mod gallery;
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
use rusty_gui::{
    ThemeMode,
    platform::portable::{Appearance, PortableHost},
};
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
rusty_gui::export_portable!(gallery::GalleryApp, create);
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
fn create(dark: bool, _reduced: bool, route: &str) -> PortableHost<gallery::GalleryApp> {
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    // The gallery owns the valid routes. One may name a preset after the section, such as
    // `controls@ember`.
    let mut app = gallery::GalleryApp::open(route, mode);
    app.samples.media.plays = true;
    #[cfg(target_arch = "wasm32")]
    app.start_navigation();
    let theme = app.active_theme.clone();
    let host = PortableHost::new(app, theme);
    #[cfg(target_arch = "wasm32")]
    let host = host
        .on_save(
            gallery::GalleryApp::changes,
            gallery::GalleryApp::apply_choices,
        )
        .on_route(gallery::GalleryApp::visit);
    host.edge_to_edge()
        .on_motion(|app, reduced| app.active_theme.motion.reduced = reduced)
        .on_appearance(|app, now: Appearance| {
            app.follow(
                if now.dark {
                    ThemeMode::Dark
                } else {
                    ThemeMode::Light
                },
                now.text_scale,
            )
        })
}
#[allow(dead_code)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    gallery::run("controls")
}
