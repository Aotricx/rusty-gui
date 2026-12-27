//! Samples of the glance cards about body and health. All readings are made up here, by the app.
use super::Make;
use rusty_gui::prelude::*;
use std::time::Duration;

/// Plays the part of a sensor: it reports each beat with the time since the one before.
struct Sensor {
    heart: HeartRate,
    until: f32,
    count: usize,
}
/// Milliseconds between the beats of somebody who sits, breathing slowly.
const INTERVALS: [f32; 9] = [842., 868., 851., 816., 790., 802., 829., 858., 835.];

impl Widget for Sensor {
    fn id(&self) -> WidgetId {
        self.heart.id()
    }
    fn wants_tick(&self) -> bool {
        self.heart.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.heart.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.heart.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.heart.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let (Event::Tick { dt_ms }, true) = (e, self.heart.is_live()) {
            self.until -= dt_ms;
            while self.until <= 0. {
                let interval = INTERVALS[self.count % INTERVALS.len()];
                self.heart.beat(interval);
                self.heart.set_bpm((60_000. / interval).round() as u16);
                self.count += 1;
                self.until += INTERVALS[self.count % INTERVALS.len()];
            }
        }
        self.heart.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &rusty_gui::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.heart.handle_accessibility_action(id, action, ctx)
    }
}

pub fn heart(size: GlanceSize) -> HeartRate {
    let day = [
        (54, 61),
        (52, 58),
        (51, 57),
        (51, 56),
        (52, 60),
        (54, 66),
        (58, 84),
        (64, 102),
        (66, 98),
        (62, 81),
        (61, 79),
        (63, 88),
        (68, 104),
        (64, 86),
        (62, 80),
        (65, 92),
        (70, 118),
        (92, 156),
        (74, 131),
        (66, 90),
        (62, 78),
    ];
    let day = day.iter().enumerate().map(|(i, h)| (i != 14).then_some(*h));
    HeartRate::new(72)
        .with_size(size)
        .with_zones([
            HeartZone::new("Rest", 0, 742),
            HeartZone::new("Easy", 70, 318),
            HeartZone::new("Steady", 95, 96),
            HeartZone::new("Hard", 120, 34),
            HeartZone::new("Peak", 145, 9),
        ])
        .with_resting(54)
        .with_highest(156, 17 * 60 + 40)
        .with_day(day, 20)
        .with_beats(INTERVALS)
}
fn heart_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(Sensor {
        heart: heart(size).with_state(state),
        until: INTERVALS[0],
        count: 0,
    })
}

fn rings_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let day = |label: &str, name: &str, values: [f64; 3]| {
        ActivityDay::new(label, name, values.map(|v| (v > 0.).then_some(v)))
    };
    Box::new(
        ActivityRings::new([
            ActivityGoal::new("Move", 412., 520.).with_unit("kcal"),
            ActivityGoal::new("Exercise", 31., 30.).with_unit("min"),
            ActivityGoal::new("Outside", 55., 90.).with_unit("min"),
        ])
        .with_days(
            [
                day("Mon", "Monday", [540., 34., 95.]),
                day("Tue", "Tuesday", [390., 12., 40.]),
                day("Wed", "Wednesday", [0., 0., 0.]),
                day("Thu", "Thursday", [470., 41., 120.]),
                day("Fri", "Friday", [0., 0., 0.]),
                day("Sat", "Saturday", [0., 0., 0.]),
                day("Sun", "Sunday", [0., 0., 0.]),
            ],
            4,
        )
        .with_size(size)
        .with_state(state),
    )
}

fn sleep_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    use SleepStage::{Awake, Deep, Dream, Light};
    let night = [
        (Awake, 9),
        (Light, 24),
        (Deep, 48),
        (Light, 21),
        (Dream, 14),
        (Light, 38),
        (Deep, 31),
        (Light, 17),
        (Awake, 4),
        (Light, 26),
        (Dream, 27),
        (Light, 44),
        (Deep, 14),
        (Light, 31),
        (Dream, 36),
        (Awake, 6),
        (Light, 29),
        (Dream, 33),
        (Awake, 4),
    ];
    let night = SleepNight::new(23 * 60 + 12, night);
    Box::new(night.with_size(size).with_state(state))
}

fn workout_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let split = |i: usize, seconds: u32| {
        let text = format!("{}:{:02}", seconds / 60, seconds % 60);
        WorkoutSplit::new(i.to_string(), 3600. / f64::from(seconds), text)
    };
    Box::new(
        WorkoutCard::new("Evening run", 24 * 60 + 36)
            .with_measures([
                WorkoutMeasure::new("Distance", "5.24", "km"),
                WorkoutMeasure::new("Pace", "4:41", "/km"),
                WorkoutMeasure::new("Heart rate", "148", "bpm"),
                WorkoutMeasure::new("Energy", "386", "kcal"),
            ])
            .with_goal("of 8 km", 5.24 / 8.)
            .with_splits([
                split(1, 296),
                split(2, 288),
                split(3, 279),
                split(4, 291),
                split(5, 272),
            ])
            .with_size(size)
            .with_state(state),
    )
}

fn breathing_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let patterns = [
        BreathPattern::new("Calm", [4., 1., 6., 1.]),
        BreathPattern::new("Even", [5., 0., 5., 0.]),
        BreathPattern::new("Box", [4., 4., 4., 4.]),
    ];
    let mut guide = BreathingGuide::new(patterns, 6)
        .with_size(size)
        .with_state(state.clone());
    if state.is_live() {
        guide.seek(14.6);
    }
    Box::new(guide)
}

fn water_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let drinks = [
        (7 * 60 + 20, 300.),
        (9 * 60 + 5, 200.),
        (11 * 60 + 40, 250.),
        (13 * 60 + 10, 400.),
        (16 * 60 + 30, 200.),
    ];
    let litres = |v: f64| match v < 1000. {
        true => (format!("{v:.0}"), "ml".into()),
        false => ((v / 1000.).to_string(), "L".into()),
    };
    Box::new(
        WaterDay::new(2000.)
            .with_drinks(drinks)
            .with_amounts([200., 300., 500.])
            .with_format(litres)
            .with_size(size)
            .with_state(state),
    )
}

fn medicines_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        DosesToday::new([
            MedicineDose::new(8 * 60, "Vitamin D", "1 tablet").with_taken(true),
            MedicineDose::new(8 * 60, "Iron", "1 capsule").with_taken(true),
            MedicineDose::new(13 * 60, "Vitamin C", "1 tablet"),
            MedicineDose::new(21 * 60, "Magnesium", "2 tablets"),
        ])
        .with_now(13 * 60 + 5)
        .with_size(size)
        .with_state(state),
    )
}

/// The days of a week with a reading of each, and `None` for a day without one.
pub fn week(values: [Option<f64>; 7]) -> impl Iterator<Item = VitalPoint> {
    let days = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    let point = |(day, value): (&str, _)| VitalPoint::new(&day[..3], day, value);
    days.into_iter().zip(values).map(point)
}
fn temperature_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let values = [36.5, 36.7, 36.6, 37.6, 37.2, 36.9, 36.7].map(Some);
    Box::new(
        VitalReading::new("Temperature", 36.7, "°C")
            .with_usual(36.2, 37.1)
            .with_points(week(values))
            .with_color(1)
            .with_size(size)
            .with_state(state),
    )
}
fn oxygen_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let values = [97., 98., 96., 97., 99., 97., 98.].map(Some);
    Box::new(
        VitalReading::new("Blood oxygen", 98., "%")
            .with_usual(95., 100.)
            .with_points(week(values))
            .with_format(|v| format!("{v:.0}"))
            .with_size(size)
            .with_state(state),
    )
}

fn steps_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let hours = [
        120, 640, 1480, 310, 190, 260, 1720, 540, 230, 180, 420, 1130, 860,
    ];
    Box::new(
        StepsToday::new(10_000)
            .with_hours(6, hours)
            .with_facts([
                ("Distance", "5.9", "km"),
                ("Floors", "12", ""),
                ("On the move", "1h 24m", ""),
            ])
            .with_size(size)
            .with_state(state),
    )
}

pub fn plan() -> Vec<IntervalPart> {
    let s = Duration::from_secs;
    let mut plan = vec![IntervalPart::new("Warm up", s(180), Effort::Easy)];
    for i in 0..8 {
        plan.push(IntervalPart::new("Sprint", s(40), Effort::Hard));
        if i < 7 {
            plan.push(IntervalPart::new("Rest", s(20), Effort::Rest));
        }
    }
    plan.push(IntervalPart::new("Cool down", s(120), Effort::Steady));
    plan
}
fn intervals(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let live = state.is_live();
    Box::new(
        IntervalTraining::new("Hill sprints", plan())
            .with_elapsed(Duration::from_millis(328_600))
            .with_running(live)
            .with_size(size)
            .with_state(state),
    )
}
/// A rest, the end, and beside them one that has not begun.
fn intervals_rest(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let gone = match (state.is_live(), size) {
        (false, _) => 0,
        (_, GlanceSize::Medium) => 9000,
        _ => 352,
    };
    let card = IntervalTraining::new("Hill sprints", plan());
    let card = card.with_elapsed(Duration::from_secs(gone));
    Box::new(card.with_running(state.is_live()).with_size(size))
}

/// Five kilometers, not quite half of them done.
pub fn rowing() -> RowingCard {
    let time = std::time::Duration::from_secs;
    RowingCard::new()
        .with_goal(5000.)
        .with_distance(2140.)
        .with_pace(time(124))
        .with_time(time(538))
        .with_rate(26.)
        .with_power(184.)
        .with_stroke([
            0., 22., 58., 84., 97., 100., 96., 87., 74., 58., 40., 22., 8., 0.,
        ])
}
fn rowing_sample(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(rowing().with_size(size).with_state(state))
}

/// Subject and card.
pub const SAMPLES: &[(&str, Make)] = &[
    ("heart-rate", heart_sample),
    ("activity", rings_sample),
    ("sleep", sleep_sample),
    ("workout", workout_sample),
    ("breathing", breathing_sample),
    ("water", water_sample),
    ("medicines", medicines_sample),
    ("temperature", temperature_sample),
    ("blood-oxygen", oxygen_sample),
    ("steps", steps_sample),
    ("intervals", intervals),
    ("intervals-rest", intervals_rest),
    ("rowing", rowing_sample),
];

/// Moments that a picture of the board does not show, for a look at them.
#[allow(dead_code)]
pub const MOMENTS: &[(&str, Make)] = &[
    ("rowing-rest", |size, state| {
        let card = rowing().with_paused(true);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("rowing-goal", |size, state| {
        let card = rowing().with_distance(5000.);
        Box::new(card.with_size(size).with_state(state))
    }),
];
