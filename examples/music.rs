//! Silent instruments. Try --widget tape, --compact, --light or --snapshot FILE.
#[path = "gallery/sheet.rs"]
mod sheet;
use rusty_gui::prelude::*;
use sheet::Sample;

#[allow(dead_code)]
#[path = "gallery/glance.rs"]
mod glance;
use glance::{Make, music::SAMPLES};

#[cfg(target_arch = "wasm32")]
rusty_gui::export_portable!(Sample, create);
#[cfg(target_arch = "wasm32")]
fn create(
    dark: bool,
    reduced: bool,
    route: &str,
) -> rusty_gui::platform::portable::PortableHost<Sample> {
    let mut theme = if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    };
    theme.motion.reduced = reduced;
    let maker = SAMPLES
        .iter()
        .find(|(key, _)| *key == route)
        .unwrap_or(&SAMPLES[0])
        .1;
    rusty_gui::platform::portable::PortableHost::new(
        Sample(maker(GlanceSize::Large, GlanceState::Live)),
        theme,
    )
    .edge_to_edge()
}

fn board(make: Make) -> Box<dyn Widget> {
    let [s, m, l] = GlanceSize::ALL.map(|size| shared(Sample(make(size, GlanceState::Live))));
    let gap = Theme::default_dark().spacing.s4;
    let fill = |height| Sizing::new(Length::Fill, Length::Fixed(height));
    let small = Sizing::new(Length::Fixed(160.), Length::Fixed(160.));
    let side = Column::new()
        .with_gap(gap)
        .push_sized(s.clone(), small)
        .push_sized(m.clone(), fill(160.));
    let desktop = Row::new()
        .with_gap(gap)
        .push_sized(l.clone(), fill(360.))
        .push_sized(side, fill(360.));
    let phone = Column::new()
        .with_gap(gap)
        .push_sized(l, fill(360.))
        .push_sized(m, fill(160.))
        .push_sized(s, small);
    Box::new(Responsive::new(phone, desktop))
}
#[allow(dead_code)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let samples: Vec<_> = SAMPLES
        .iter()
        .map(|&(name, make)| (name, move || board(make)))
        .collect();
    sheet::run_wide("Music", &samples, 848)
}
