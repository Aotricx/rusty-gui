//! One application entry point shared by WebAssembly, UIKit and Android.
#[allow(dead_code)]
mod gallery;
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
use rusty_gui::{ThemeMode, platform::portable::PortableHost};
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
rusty_gui::export_portable!(gallery::GalleryApp, create);
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
fn create(dark: bool, _reduced: bool, route: &str) -> PortableHost<gallery::GalleryApp> {
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    let section = gallery::SECTIONS
        .iter()
        .find(|(id, _, _)| *id == route)
        .map_or("controls", |(id, _, _)| *id);
    let app = gallery::GalleryApp::new(section, mode);
    let theme = app.active_theme.clone();
    PortableHost::new(app, theme)
        .on_motion(|app, reduced| app.active_theme.motion.reduced = reduced)
}
#[allow(dead_code)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    gallery::run("controls")
}
