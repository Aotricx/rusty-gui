//! Instruments for daily life and health.
use super::Make;
use rusty_gui::prelude::*;

/// The night somebody plans for weekdays.
pub fn bedtime() -> BedtimeDial {
    BedtimeDial::new("Weekdays", 22 * 60 + 45, 7 * 60)
        .with_goal(8 * 60)
        .with_now(18 * 60 + 40)
}
fn bedtime_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(bedtime().with_size(size).with_state(state))
}

/// Two weeks of readings, two in some days.
pub fn pressure() -> PressureLog {
    let readings = [
        (131., 86., 71., "Mon 14, 7:30"),
        (128., 83., 66., "Tue 15, 7:45"),
        (134., 88., 74., "Tue 15, 21:10"),
        (126., 82., 64., "Thu 17, 7:35"),
        (129., 85., 69., "Fri 18, 7:40"),
        (122., 80., 63., "Sat 19, 9:05"),
        (125., 79., 65., "Mon 21, 7:30"),
        (121., 81., 67., "Tue 22, 7:50"),
        (117., 77., 61., "Wed 23, 7:40"),
        (119., 78., 64., "Thu 24, 8:15"),
        (123., 79., 66., "Fri 25, 9:20"),
        (118., 76., 62., "Today, 7:40"),
    ];
    let reading = |(high, low, pulse, at)| PressureReading::new(high, low, at).with_pulse(pulse);
    PressureLog::new("Blood pressure", readings.map(reading)).with_ranges(60.0..=80., 90.0..=120.)
}
fn pressure_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(pressure().with_size(size).with_state(state))
}

/// The twelfth day of a cycle.
pub fn cycle() -> CycleRing {
    let mut ring = CycleRing::new("Cycle", 28, 12)
        .with_phases([
            CyclePhase::new("Period", 1..=5, 7),
            CyclePhase::new("Fertile", 11..=16, 2).expected(),
        ])
        .with_notes(["Cramps", "Tired", "Headache"]);
    for (day, note) in [(1, 0), (2, 0), (3, 1), (8, 2), (12, 1)] {
        ring.set_note(day, note, true);
    }
    ring
}
fn cycle_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(cycle().with_size(size).with_state(state))
}

/// A good day after a mixed week.
pub fn mood() -> MoodDay {
    let days = [
        ("Mon", Some(0.55)),
        ("Tue", Some(0.3)),
        ("Wed", Some(0.08)),
        ("Thu", None),
        ("Fri", Some(0.5)),
        ("Sat", Some(0.95)),
    ];
    let mut day = MoodDay::new("Sunday")
        .with_mood(0.74)
        .with_days(days)
        .with_reasons(["Sleep", "Work", "Family", "Sport"]);
    day.set_reason(2, true);
    day
}
fn mood_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(mood().with_size(size).with_state(state))
}

/// The day of a baby who sleeps now.
pub fn care() -> CareDay {
    let kinds = [
        CareKind::new("Sleep", CareSign::Sleep, 6).lasting(),
        CareKind::new("Bottle", CareSign::Bottle, 0),
        CareKind::new("Diaper", CareSign::Diaper, 2),
        CareKind::new("Bath", CareSign::Drop, 3),
    ];
    let sleep = |from, to| CareEntry::between(0, from, to);
    let at = CareEntry::at;
    CareDay::new("Mia", kinds)
        .with_now(14 * 60 + 25)
        .with_entries([
            sleep(-490, -400),
            sleep(-270, 95),
            sleep(125, 395),
            sleep(555, 640),
            at(0, 13 * 60 + 43),
            at(1, -540),
            at(1, -300),
            at(1, 105),
            at(1, 405),
            at(1, 660),
            at(1, 805),
            at(2, -525),
            at(2, -310),
            at(2, 112),
            at(2, 415),
            at(2, 650),
            at(3, -340),
        ])
}
fn care_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(care().with_size(size).with_state(state))
}

/// A shelf that hangs a little to the right.
pub fn level() -> SpiritLevel {
    SpiritLevel::new("Shelf").with_tilt([1.4, -0.6])
}
fn level_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(level().with_size(size).with_state(state))
}

/// A recipe with three pours.
pub fn pours() -> [PourStep; 3] {
    [
        PourStep::new("Bloom", 0., 12., 50.),
        PourStep::new("Second pour", 45., 70., 150.),
        PourStep::new("Last pour", 90., 115., 250.),
    ]
}
/// A cup in the middle of its second pour.
pub fn pour() -> PourOver {
    // What a hand does: a bit late, a bit uneven.
    let trace = (0..=120).map(|i| {
        let sec = i as f32 * 0.5;
        let first = 52. * ((sec - 1.) / 11.).clamp(0., 1.);
        let second = 4.3 * (sec - 46.).max(0.) + (sec * 0.9).sin() * (sec - 46.).clamp(0., 1.5);
        (sec, first + second)
    });
    PourOver::new("Morning cup", 165., pours())
        .with_trace(trace)
        .with_elapsed(60.)
}
fn pour_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let mut brew = pour().with_size(size).with_state(state);
    brew.set_running(true);
    Box::new(brew)
}

/// Five sets of squats, two of them done.
pub fn barbell() -> BarbellLoad {
    BarbellLoad::new("Back squat", 122.5)
        .with_sets([5; 5])
        .with_done(2)
}
fn barbell_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(barbell().with_size(size).with_state(state))
}

/// Ten kilometers over two hills.
pub fn run() -> RunSplits {
    let splits = [
        (326., 38.),
        (318., 47.),
        (331., 66.),
        (322., 78.),
        (296., 61.),
        (301., 44.),
        (312., 48.),
        (334., 71.),
        (293., 52.),
        (289., 33.),
    ];
    let whole = splits.map(|(seconds, height)| RunSplit::new(seconds, height));
    let last = RunSplit::new(116., 31.).with_length(0.4);
    RunSplits::new("Morning run", 32., whole.into_iter().chain([last]))
}
fn run_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(run().with_size(size).with_state(state))
}

/// A tempo for a walk.
pub fn metronome() -> Metronome {
    Metronome::new("Metronome", 96)
}
fn metronome_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(metronome().with_size(size).with_state(state))
}

/// The A string of a guitar, a little too low.
pub fn tuner() -> PitchTuner {
    let mut tuner = PitchTuner::new("Guitar").with_strings(TunerString::guitar());
    tuner.set_pitch(Some(109.2));
    tuner
}
fn tuner_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(tuner().with_size(size).with_state(state))
}

/// A week with a day for the legs and one for the back.
pub fn muscles() -> MuscleMap {
    MuscleMap::new("This week")
        .with_load(Muscle::Quads, 0.95, "Yesterday")
        .with_load(Muscle::Glutes, 0.7, "Yesterday")
        .with_load(Muscle::Hamstrings, 0.55, "Yesterday")
        .with_load(Muscle::Calves, 0.3, "Yesterday")
        .with_load(Muscle::Lats, 0.6, "3 days ago")
        .with_load(Muscle::UpperBack, 0.45, "3 days ago")
        .with_load(Muscle::Biceps, 0.5, "3 days ago")
        .with_load(Muscle::Shoulders, 0.2, "5 days ago")
}
fn muscles_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(muscles().with_size(size).with_state(state))
}

/// Subject and card.
pub const SAMPLES: &[(&str, Make)] = &[
    ("bedtime-dial", bedtime_sample),
    ("pressure-log", pressure_sample),
    ("cycle-ring", cycle_sample),
    ("mood-day", mood_sample),
    ("care-day", care_sample),
    ("spirit-level", level_sample),
    ("pour-over", pour_sample),
    ("barbell-load", barbell_sample),
    ("muscle-map", muscles_sample),
    ("run-splits", run_sample),
    ("metronome", metronome_sample),
    ("pitch-tuner", tuner_sample),
];

/// Moments that a picture of the board does not show, for a look at them.
#[allow(dead_code)]
pub const MOMENTS: &[(&str, Make)] = &[];
