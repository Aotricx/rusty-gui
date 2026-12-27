//! Cards for free time: plants, the sky, things that are made, music and the sea.
use super::Make;
use rusty_gui::prelude::*;

pub fn pots() -> PlantCare {
        PlantCare::new([
            HousePlant::new("Monstera", PlantKind::Leafy, 54.)
                .with_next("in 4 days")
                .with_light("Bright"),
            HousePlant::new("Fern", PlantKind::Fern, 19.)
                .with_next("Today")
                .with_light("Shade"),
            HousePlant::new("Cactus", PlantKind::Cactus, 22.)
                .with_next("in 9 days")
                .with_light("Full sun"),
            HousePlant::new("Daisies", PlantKind::Flower, 61.)
                .with_next("in 2 days")
                .with_light("Bright"),
        ])
}

fn plants(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        pots()
            .with_size(size)
        .with_state(state),
    )
}
/// One that is well, and beside it one that is not.
fn plants_well(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let dry = !state.is_live();
    let plant = |name: &str, kind, moisture: f32| HousePlant::new(name, kind, moisture);
    let row = match size {
        GlanceSize::Small if dry => vec![plant("Daisies", PlantKind::Flower, 12.)],
        GlanceSize::Small => vec![plant("Monstera", PlantKind::Leafy, 58.)],
        _ => vec![
            plant("Snake plant", PlantKind::Blades, 31.).with_next("in 6 days"),
            plant("Monstera", PlantKind::Leafy, 14.).with_next("Today"),
            plant("Daisies", PlantKind::Flower, 20.).with_next("Today"),
        ],
    };
    Box::new(PlantCare::new(row).with_size(size))
}

pub fn night(now: u16) -> SkyTonight {
    let at = |h: u16, m: u16| h * 60 + m;
    SkyTonight::new(
        at(17, 40),
        at(6, 50),
        [
            SkyObject::new(SkyKind::Moon(0.38), "Moon", at(13, 10), at(23, 50)).with_height(48.),
            SkyObject::new(SkyKind::Planet, "Jupiter", at(18, 50), at(8, 30)).with_height(66.),
            SkyObject::new(SkyKind::Ringed, "Saturn", at(15, 20), at(2, 40)).with_height(36.),
            SkyObject::new(SkyKind::Red, "Mars", at(23, 35), at(12, 0)).with_height(52.),
            SkyObject::new(SkyKind::Station, "Space station", at(21, 42), at(21, 48))
                .with_height(74.)
                .with_note("West to north"),
        ],
    )
    .with_now(now)
}
fn sky(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let sky = night(21 * 60 + 18).with_clouds(0.1);
    Box::new(sky.with_size(size).with_state(state))
}
/// The station passes, and beside it an evening with clouds.
fn sky_pass(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let sky = match state.is_live() {
        true => night(21 * 60 + 45).with_clouds(0.),
        false => night(17 * 60 + 20).with_clouds(0.8),
    };
    Box::new(sky.with_size(size))
}

fn print(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        PrintJob::new("Vase", 220)
            .with_stage(PrintStage::Printing)
            .with_layer(142)
            .with_left(48)
            .with_heat("215°", "60°")
            .with_size(size)
            .with_state(state),
    )
}
/// Done, waiting, and beside them one that ran out of filament.
fn print_done(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let job = PrintJob::new("Pawn", 180)
        .with_shape(PrintShape::Pawn)
        .with_color(6)
        .with_heat("205°", "55°");
    let job = match (state.is_live(), size) {
        (false, _) => job
            .with_layer(96)
            .with_stage(PrintStage::Fault("Out of filament".into())),
        (_, GlanceSize::Medium) => PrintJob::new("Bowl", 90)
            .with_shape(PrintShape::Bowl)
            .with_color(1)
            .with_layer(40)
            .with_left(95)
            .with_stage(PrintStage::Paused),
        _ => job.with_layer(180).with_stage(PrintStage::Done),
    };
    Box::new(job.with_size(size))
}

fn drums(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let live = state.is_live();
    let set = [
        DrumPad::new("Kick", 1).with_steps([0, 6, 8, 14]),
        DrumPad::new("Snare", 4).with_steps([4, 12]),
        DrumPad::new("Clap", 6).with_steps([12]),
        DrumPad::new("Rim", 0).with_steps([3, 11]),
        DrumPad::new("Hat", 2).with_steps([0, 2, 4, 6, 8, 10, 12, 14]),
        DrumPad::new("Open", 5).with_steps([7]),
        DrumPad::new("Tom", 3).with_steps([13, 15]),
        DrumPad::new("Bell", 7).with_steps([5]),
    ];
    Box::new(
        DrumPads::new("Studio kit", set)
            .with_tempo(96.)
            .with_playing(live && size != GlanceSize::Medium)
            .with_size(size)
            .with_state(state),
    )
}

fn boat(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        SailingCard::new("Blue Heron", 6.2)
            .with_wind(52., 14.)
            .with_heading(215.)
            .with_depth(18.4, 3.)
            .with_goal("3.2 nm")
            .with_size(size)
            .with_state(state),
    )
}
/// Before the wind in shallow water, and beside it at anchor.
fn boat_shallow(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let boat = SailingCard::new("Blue Heron", 4.1)
        .with_wind(-138., 9.)
        .with_heading(80.)
        .with_depth(2.4, 3.);
    let boat = match (state.is_live(), size) {
        (false, _) => SailingCard::new("Blue Heron", 0.)
            .with_wind(4., 6.)
            .with_heading(20.)
            .with_depth(5.2, 3.)
            .with_stage(SailStage::Anchored),
        (_, GlanceSize::Medium) => boat.with_stage(SailStage::Motoring).with_depth(9., 3.),
        _ => boat,
    };
    Box::new(boat.with_size(size))
}

/// Subject and card.
pub const SAMPLES: &[(&str, Make)] = &[
    ("plants", plants),
    ("plants-well", plants_well),
    ("sky", sky),
    ("sky-pass", sky_pass),
    ("print", print),
    ("print-done", print_done),
    ("drums", drums),
    ("boat", boat),
    ("boat-shallow", boat_shallow),
];
