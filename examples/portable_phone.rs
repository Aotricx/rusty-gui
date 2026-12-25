//! The app in `phone.rs` for `mobile/`, as `portable.rs` is for the gallery.
#[allow(dead_code)]
#[path = "phone.rs"]
mod phone;
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
use phone::app::PhoneApp;
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
rusty_gui::export_portable!(PhoneApp, create);
#[cfg(any(target_arch = "wasm32", target_os = "ios", target_os = "android"))]
fn create(
    dark: bool,
    _reduced: bool,
    route: &str,
) -> rusty_gui::platform::portable::PortableHost<PhoneApp> {
    use rusty_gui::ThemeMode;
    fn theme(dark: bool, text: f32) -> rusty_gui::Theme {
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        phone::theme(mode, text)
    }
    let mut app = PhoneApp::new(true);
    app.visit(route);
    rusty_gui::platform::portable::PortableHost::new(app, theme(dark, 1.))
        .edge_to_edge()
        .on_route(PhoneApp::visit)
        .on_save(PhoneApp::save, PhoneApp::restore)
        .on_appearance(|_, now| theme(now.dark, now.text_scale))
}
