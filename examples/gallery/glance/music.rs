//! Silent instruments with a patch, mix and playback positions.
use super::Make;
use rusty_gui::prelude::*;

pub const SAMPLES: &[(&str, Make)] = &[
    ("patch", |s, state| {
        Box::new(
            PatchSynth::new()
                .with_routes([Some(1), Some(0), None])
                .with_size(s)
                .with_state(state),
        )
    }),
    ("vinyl", |s, state| {
        let mut deck = Turntable::new();
        deck.set_position(38);
        Box::new(deck.with_size(s).with_state(state))
    }),
    ("loop", |s, state| {
        let mut loops =
            LoopStation::new().with_tracks([LoopMode::Play, LoopMode::Overdub, LoopMode::Empty]);
        loops.set_progress([68, 32, 0]);
        Box::new(loops.with_size(s).with_state(state))
    }),
    ("eq", |s, state| {
        Box::new(
            GraphicEq::new()
                .with_gains([6, 2, -4, 5, 3])
                .with_size(s)
                .with_state(state),
        )
    }),
    ("tape", |s, state| {
        let mut deck = TapeDeck::new();
        deck.set_position(32);
        Box::new(deck.with_size(s).with_state(state))
    }),
    ("guitar", |s, state| {
        Box::new(GuitarChords::new().with_size(s).with_state(state))
    }),
    ("field", |s, state| {
        Box::new(Theremin::new().with_size(s).with_state(state))
    }),
    ("kalimba", |s, state| {
        Box::new(Kalimba::new().with_size(s).with_state(state))
    }),
    ("envelope", |s, state| {
        Box::new(AmpEnvelope::new().with_size(s).with_state(state))
    }),
    ("fifths", |s, state| {
        Box::new(FifthsWheel::new().with_size(s).with_state(state))
    }),
];
