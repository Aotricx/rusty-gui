//! The Workplace example in the portable browser host.
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)] // The native screenshot and test paths share this module.
#[path = "workplace/app.rs"]
mod app;
#[cfg(target_arch = "wasm32")]
use rusty_gui::{Theme, platform::portable::PortableHost};

#[cfg(target_arch = "wasm32")]
rusty_gui::export_portable!(app::parts::Root, create);

#[cfg(target_arch = "wasm32")]
fn create(dark: bool, reduced: bool, _: &str) -> PortableHost<app::parts::Root> {
    let mut theme = if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    };
    theme.motion.reduced = reduced;
    let mut root = app::open("welcome").root;
    root.set_theme(theme.clone());
    PortableHost::new(root, theme).edge_to_edge()
}
