//! Browser version of the generated plate example.
#[cfg(target_arch = "wasm32")]
#[path = "common/plate.rs"]
mod plate;
#[cfg(target_arch = "wasm32")]
rusty_gui::export_portable!(Box<dyn rusty_gui::Widget>, create);
#[cfg(target_arch = "wasm32")]
fn create(
    dark: bool,
    _: bool,
    route: &str,
) -> rusty_gui::platform::portable::PortableHost<Box<dyn rusty_gui::Widget>> {
    use rusty_gui::{Theme, platform::portable::PortableHost};
    let theme = if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    };
    let sample: Box<dyn rusty_gui::Widget> =
        if matches!(route, "section" | "changes" | "handles" | "color") {
            Box::new(plate::demo(false, route))
        } else {
            Box::new(plate::sample(route == "large"))
        };
    PortableHost::new(
        Box::new(rusty_gui::WindowRoot::new(sample)) as Box<dyn rusty_gui::Widget>,
        theme,
    )
    .edge_to_edge()
}
