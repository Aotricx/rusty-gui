//! Cards for work: a release on its way out, and the machines that it runs on.
use super::Make;
use rusty_gui::prelude::*;

const STEPS: [&str; 5] = ["Build", "Test", "Sign", "Upload", "Review"];

/// A release whose first steps are done.
pub fn release() -> ReleaseLaunch {
    use StepState::{Done, Running};
    ReleaseLaunch::new("Website 2.4", STEPS).with_steps([Done, Done, Running])
}
/// The same with every step done. Somebody has to pull the lever.
pub fn ready() -> ReleaseLaunch {
    ReleaseLaunch::new("Website 2.4", STEPS).with_steps([StepState::Done; 5])
}
fn release_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(release().with_size(size).with_state(state))
}
fn ready_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(ready().with_size(size).with_state(state))
}

/// A rack in which one machine needs somebody.
pub fn rack() -> ServerRack {
    let past = |low: f32, high: f32, seed: usize| {
        (0..24).map(move |i| {
            let wave = ((i * 7 + seed * 5) % 11) as f32 / 11.;
            let hill = (i as f32 * 0.26 + seed as f32).sin() * 0.5 + 0.5;
            low + (high - low) * (0.35 * wave + 0.65 * hill)
        })
    };
    ServerRack::new(
        "Rack 4",
        [
            RackUnit::new(RackKind::Switch, "Switch")
                .with_load(0.34)
                .with_past(past(0.1, 0.5, 1))
                .with_fact("41 °C", "Heat")
                .with_fact("3.1 Gbit/s", "Now"),
            RackUnit::new(RackKind::Server, "web-1")
                .with_load(0.46)
                .with_past(past(0.2, 0.6, 2))
                .with_fact("52 °C", "Heat")
                .with_fact("94 days", "Up"),
            RackUnit::new(RackKind::Server, "web-2")
                .with_load(0.38)
                .with_past(past(0.2, 0.55, 3))
                .with_fact("51 °C", "Heat")
                .with_fact("94 days", "Up"),
            RackUnit::new(RackKind::Server, "jobs-1")
                .with_load(0.87)
                .with_past(past(0.4, 0.95, 4))
                .with_fact("68 °C", "Heat")
                .with_fact("12 days", "Up"),
            RackUnit::new(RackKind::Storage, "files-1")
                .with_load(0.93)
                .with_state(RackState::Warning("Almost full".into()))
                .with_past(past(0.82, 0.94, 0))
                .with_fact("44 °C", "Heat")
                .with_fact("2.8 TB", "Free"),
            RackUnit::new(RackKind::Server, "spare").with_state(RackState::Off),
            RackUnit::new(RackKind::Power, "Battery")
                .with_load(1.)
                .with_fact("38 min", "Lasts"),
        ],
    )
}
fn rack_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(rack().with_size(size).with_state(state))
}

/// Subject and card.
pub const SAMPLES: &[(&str, Make)] = &[
    ("release", release_sample),
    ("release-ready", ready_sample),
    ("server-rack", rack_sample),
];

/// Moments that a picture of the board does not show, for a look at them.
#[allow(dead_code)]
pub const MOMENTS: &[(&str, Make)] = &[
    ("release-failed", |size, state| {
        use StepState::{Done, Failed};
        let card = release().with_steps([Done, Failed, StepState::Waiting]);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("release-rising", |size, state| {
        let card = ready().with_stage(LaunchStage::Rising);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("release-takeoff", |size, state| {
        let mut card = ready().with_size(size).with_state(state);
        card.set_stage(LaunchStage::Rising);
        Box::new(card)
    }),
    ("release-live", |size, state| {
        let card = ready().with_stage(LaunchStage::Live);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("rack-well", |size, state| {
        let mut card = rack().with_size(size).with_state(state);
        let unit = |i: usize| {
            RackUnit::new(RackKind::Server, format!("node-{}", i + 1))
                .with_load(0.2 + 0.09 * i as f32)
                .with_past([0.2, 0.3, 0.5, 0.4, 0.6, 0.5])
        };
        card.set_units((0..8).map(unit));
        card.set_shown(Some(2));
        Box::new(card)
    }),
    ("rack-down", |size, state| {
        let card = ServerRack::new(
            "Rack 4",
            [
                RackUnit::new(RackKind::Switch, "Switch").with_load(0.2),
                RackUnit::new(RackKind::Server, "web-1").with_load(0.92),
                RackUnit::new(RackKind::Server, "web-2")
                    .with_state(RackState::Down("No answer since 14:32".into())),
                RackUnit::new(RackKind::Power, "Battery").with_load(0.7),
            ],
        );
        Box::new(card.with_size(size).with_state(state))
    }),
];
