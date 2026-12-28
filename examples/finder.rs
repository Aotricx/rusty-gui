//! An individual example on the All widgets page.
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
#[path = "finder/mod.rs"]
mod finder;
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
#[path = "gallery/glance.rs"]
mod glance;

#[cfg(target_arch = "wasm32")]
rusty_gui::export_portable!(finder::Preview, create);

#[cfg(target_arch = "wasm32")]
fn create(
    dark: bool,
    reduced: bool,
    route: &str,
) -> rusty_gui::platform::portable::PortableHost<finder::Preview> {
    use rusty_gui::{platform::portable::PortableHost, prelude::*};
    let mut fields = route.split('/');
    let name = fields.next().unwrap_or_default();
    let size = match fields.next() {
        Some("small") => GlanceSize::Small,
        Some("medium") => GlanceSize::Medium,
        _ => GlanceSize::Large,
    };
    let option = fields.next();
    let state = match option {
        Some("stale") => GlanceState::Stale("12 min ago".into()),
        Some("offline") => GlanceState::Offline("Offline".into()),
        Some("missing") => GlanceState::Missing("No reading".into()),
        _ => GlanceState::Live,
    };
    let samples = finder::samples();
    let selected = samples
        .iter()
        .find(|s| s.name == name)
        .unwrap_or(&samples[0]);
    let mut theme = if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    };
    theme.motion.reduced = reduced;
    PortableHost::new(
        selected.preview(size, state, option == Some("disabled")),
        theme,
    )
    .edge_to_edge()
}
