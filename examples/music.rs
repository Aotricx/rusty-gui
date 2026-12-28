//! Silent instruments. Try --widget tape, --compact, --light or --snapshot FILE.
#[path = "gallery/sheet.rs"]
mod sheet;
use rusty_gui::prelude::*;
use sheet::Sample;

type Instrument = fn(GlanceSize) -> Box<dyn Widget>;
const STUDIO: &[(&str, Instrument)] = &[
    ("patch", |s| {
        Box::new(
            PatchSynth::new()
                .with_routes([Some(1), Some(0), None])
                .with_size(s),
        )
    }),
    ("vinyl", |s| {
        let mut deck = Turntable::new();
        deck.set_position(38);
        Box::new(deck.with_size(s))
    }),
    ("loop", |s| {
        let mut loops =
            LoopStation::new().with_tracks([LoopMode::Play, LoopMode::Overdub, LoopMode::Empty]);
        loops.set_progress([68, 32, 0]);
        Box::new(loops.with_size(s))
    }),
    ("eq", |s| {
        Box::new(GraphicEq::new().with_gains([6, 2, -4, 5, 3]).with_size(s))
    }),
    ("tape", |s| {
        let mut deck = TapeDeck::new();
        deck.set_position(32);
        Box::new(deck.with_size(s))
    }),
    ("guitar", |s| Box::new(GuitarChords::new().with_size(s))),
    ("field", |s| Box::new(Theremin::new().with_size(s))),
    ("kalimba", |s| Box::new(Kalimba::new().with_size(s))),
    ("envelope", |s| Box::new(AmpEnvelope::new().with_size(s))),
    ("fifths", |s| Box::new(FifthsWheel::new().with_size(s))),
];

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
    let maker = STUDIO
        .iter()
        .find(|(key, _)| *key == route)
        .unwrap_or(&STUDIO[0])
        .1;
    rusty_gui::platform::portable::PortableHost::new(Sample(maker(GlanceSize::Large)), theme)
        .edge_to_edge()
}

fn board(make: Instrument) -> Box<dyn Widget> {
    let [s, m, l] = GlanceSize::ALL.map(|size| shared(Sample(make(size))));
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
    let samples: Vec<_> = STUDIO
        .iter()
        .map(|&(name, make)| (name, move || board(make)))
        .collect();
    sheet::run_wide("Music", &samples, 848)
}
