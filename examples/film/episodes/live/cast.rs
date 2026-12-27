//! The 42 cards, and what an app would tell each of them. All readings are made up, and time runs
//! faster here than in life.
use super::plan::*;
use crate::{gallery, kit::motion::*};
use rusty_gui::{SimpleDate, prelude::*};
use std::time::Duration;

/// A moment as a card sees it.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    /// Seconds of the film.
    pub t: f32,
    pub dt: f32,
    /// Seconds since the card came on.
    pub own: f32,
    /// The number of the beat, or of the half beat, that begins now.
    pub beat: Option<i32>,
    pub half: Option<i32>,
}
/// What an app does with its card, sixty times a second.
pub type Drive = Box<dyn FnMut(Now)>;
type Card = (Box<dyn Widget>, Drive);

fn on<W: Widget + 'static>(widget: W, mut app: impl FnMut(&mut W, Now) + 'static) -> Card {
    let card = shared(widget);
    let mine = card.clone();
    (
        Box::new(card),
        Box::new(move |now| app(&mut mine.borrow_mut(), now)),
    )
}
const fn secs(s: u64) -> Duration {
    Duration::from_secs(s)
}
/// Between 0 and 1, once in `long` seconds.
fn wave(t: f32, long: f32) -> f32 {
    0.5 - 0.5 * (t / long * std::f32::consts::TAU).cos()
}

/// Every card of the set once, by a short name.
pub const ALL: [&str; 42] = [
    "drums",
    "espresso",
    "vacuum",
    "intervals",
    "plants",
    "sky",
    "print",
    "boat",
    "heart",
    "rings",
    "sleep",
    "workout",
    "breath",
    "water",
    "doses",
    "warmth",
    "steps",
    "thermostat",
    "light",
    "energy",
    "car",
    "air",
    "washer",
    "lock",
    "music",
    "batteries",
    "timers",
    "alarm",
    "world",
    "meeting",
    "ticker",
    "budget",
    "countdown",
    "score",
    "way",
    "speed",
    "flight",
    "parcel",
    "compass",
    "track",
    "weather",
    "bus",
];

/// The card `name`. A part after a dash is a card with something special to do in one scene.
pub fn card(name: &str) -> Card {
    match name {
        "drums" | "drums-hand" | "drums-wall" => drums(name),
        "espresso" => espresso(),
        "vacuum" => vacuum(),
        "intervals" => intervals(),
        "plants" => plants(),
        "sky" | "sky-hand" => sky(name == "sky"),
        "print" | "print-last" | "print-done" => print(name),
        "boat" | "boat-round" => boat(name == "boat-round"),
        "heart" => heart(),
        "rings" => rings(),
        "sleep" => sleep(),
        "workout" => workout(),
        "breath" => breath(),
        "water" => water(),
        "doses" => doses(),
        "warmth" => warmth(),
        "steps" => steps(),
        "thermostat" => thermostat(),
        "light" | "light-hand" | "light-wall" => light(name),
        "energy" => energy(),
        "car" => car(),
        "air" => air(),
        "washer" => washer(),
        "lock" => lock(),
        "music" => music(),
        "batteries" => batteries(),
        "timers" => timers(),
        "alarm" => alarm(),
        "world" | "world-hand" => world(name == "world"),
        "meeting" => meeting(),
        "ticker" => ticker(),
        "budget" => budget(),
        "countdown" => countdown(),
        "score" => score(),
        "way" => way(),
        "speed" => speed(),
        "flight" => flight(),
        "parcel" => parcel(),
        "compass" | "compass-round" => compass(name == "compass-round"),
        "track" => track(),
        "weather" | "weather-hand" => weather(name == "weather"),
        // Every name is in `ALL`, so this is the last one.
        _ => bus(),
    }
}

/// How far everything has turned while the camera goes around, in degrees.
pub fn heading(t: f32) -> f32 {
    let b = t / BEAT;
    TURNS
        .iter()
        .map(|turn| 34. * spring((b - turn) * BEAT, 1.6, 0.7))
        .sum()
}
/// The layer of the vase that is printed in front of everybody.
pub fn layer(t: f32) -> f32 {
    let k = span(t, at(PRINT), at(DONE));
    220. * (0.12 + 0.88 * (0.35 * k + 0.65 * k * k))
}

fn drums(name: &str) -> Card {
    let (alone, last) = (name != "drums-hand", name == "drums-wall");
    let pads = PADS
        .map(|(name, color, steps)| DrumPad::new(name, color).with_steps(steps.iter().copied()));
    on(
        DrumPads::new("Studio kit", pads).with_tempo(BPM),
        move |c, now| {
            // It is quiet before the last hit, as the music is.
            if last && now.t > at(LAST - 1.) {
                c.set_playing(false);
                return;
            }
            // Four beats are one round of the loop.
            if alone && !c.is_playing() && now.beat.is_some_and(|b| b % 4 == 0) {
                c.set_playing(true);
            }
        },
    )
}
fn espresso() -> Card {
    let recipes = [("Ristretto", 24.), ("Espresso", 36.), ("Lungo", 60.)];
    let recipes = recipes.map(|(name, grams)| ShotRecipe::new(name, grams));
    let card = EspressoShot::new("Coffee bar", recipes)
        .with_recipe(1)
        .with_stage(EspressoStage::Brewing)
        .with_shot(6., 4.)
        .with_water("93°");
    on(card, |c, now| {
        let s = (6. + now.own * 2.4).min(29.);
        c.set_shot(s, ((s - 5.) * 1.5).min(36.));
        c.set_pressure(Some(8.9 + 0.3 * (now.t * 5.).sin()));
        if s >= 29. {
            c.set_stage(EspressoStage::Done);
        }
    })
}
fn vacuum() -> Card {
    let robot = gallery::home::robot(VacuumStage::Cleaning);
    let mut far = 0.;
    let mut area = 21.;
    on(robot, move |c, now| {
        // Lanes through the rest of the living room and back, at the pace of the music.
        far += now.dt * 5.2;
        let lane = (far / 4.6_f32).floor();
        let k = far / 4.6 - lane;
        let up = lane as i32 % 2 == 0;
        let y = if up {
            mix(0.45, 4.6, k)
        } else {
            mix(4.6, 0.45, k)
        };
        let x = 6.1 + (lane * 0.34) % 2.6;
        c.go_to(Point::new(x, y));
        area += now.dt * 0.9;
        c.set_done(area, 26 + (now.own * 1.2) as u32);
    })
}
fn intervals() -> Card {
    let card = IntervalTraining::new("Hill sprints", gallery::body::plan())
        .with_elapsed(Duration::from_millis(300_000))
        .with_running(true);
    on(card, |c, now| {
        // Three seconds in one.
        c.set_elapsed(Duration::from_secs_f32(300. + now.own * 5.));
    })
}
fn plants() -> Card {
    let mut wet = [54_f32, 19., 22., 61.];
    on(gallery::free::pots(), move |c, now| {
        if let Some(i) = c.take_watered() {
            wet[i] = 82.;
        }
        if let Some(b) = now.beat.filter(|b| b % 2 == 0) {
            wet[(b / 2) as usize % 4] = 78.;
        }
        for (i, w) in wet.iter_mut().enumerate() {
            *w = (*w - now.dt * 11.).max(14.);
            c.set_moisture(i, Some(*w));
        }
    })
}
fn sky(alone: bool) -> Card {
    let card = gallery::free::night(18 * 60 + 40).with_clouds(0.05);
    on(card, move |c, now| {
        if alone {
            c.set_now((18. * 60. + 40. + now.own * 48.).min(1439.) as u16);
        }
    })
}
fn print(name: &str) -> Card {
    let (last, done) = (name == "print-last", name == "print-done");
    let card = PrintJob::new("Vase", 220)
        .with_stage(PrintStage::Printing)
        .with_heat("215°", "60°");
    on(card, move |c, now| {
        let layer = match (last, done) {
            (true, _) => layer(now.t),
            (_, true) => 220.,
            _ => 24. + now.own * 34.,
        };
        let layer = layer.min(220.) as u32;
        c.set_layer(layer);
        c.set_left(Some((220 - layer) / 2 + 1));
        if layer == 220 {
            c.set_stage(PrintStage::Done);
        }
    })
}
fn boat(round: bool) -> Card {
    let card = SailingCard::new("Blue Heron", 6.2)
        .with_wind(52., 14.)
        .with_heading(215.)
        .with_depth(18.4, 3.)
        .with_goal("3.2 nm");
    on(card, move |c, now| {
        let turn = if round {
            heading(now.t) - 6. * 34.
        } else {
            38. * (now.t * 1.5).sin()
        };
        let mut by = 52. - turn;
        // Nobody sails straight into the wind.
        if by.abs() < 34. {
            by = 34. * if by < 0. { -1. } else { 1. };
        }
        c.set_heading(215. + turn);
        c.set_wind(by, 14. + 3. * (now.t * 2.3).sin());
        c.set_speed(6.4 + 1.1 * (now.t * 1.9).sin());
        c.set_depth(18.4 + 2. * (now.t * 0.8).sin());
    })
}

fn heart() -> Card {
    let mut card = gallery::body::heart(GlanceSize::Small).with_beats([BEAT * 1000.; 12]);
    card.set_size(None);
    card.set_bpm(BPM as u16);
    on(card, |c, now| {
        if now.beat.is_some() {
            c.beat(BEAT * 1000.);
        }
    })
}
fn rings() -> Card {
    let card = ActivityRings::new([
        ActivityGoal::new("Move", 180., 520.).with_unit("kcal"),
        ActivityGoal::new("Exercise", 9., 30.).with_unit("min"),
        ActivityGoal::new("Outside", 14., 90.).with_unit("min"),
    ]);
    on(card, |c, now| {
        if now.beat.is_some() {
            let k = f64::from(now.own);
            c.set_value(0, (180. + 62. * k).min(640.).round());
            c.set_value(1, (9. + 3.6 * k).min(41.).round());
            c.set_value(2, (14. + 9. * k).min(104.).round());
        }
    })
}
fn sleep() -> Card {
    use SleepStage::{Awake, Deep, Dream, Light};
    let night = [
        (Awake, 9),
        (Light, 24),
        (Deep, 48),
        (Light, 35),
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
    ];
    // The night goes by.
    let until = move |minutes: u32| {
        let mut left = minutes;
        night.map(|(stage, long)| {
            let one = long.min(left);
            left -= one;
            (stage, one)
        })
    };
    let from = 23 * 60 + 12;
    on(SleepNight::new(from, until(150)), move |c, now| {
        c.set_night(from, until(150 + (now.own * 62.) as u32));
    })
}
fn workout() -> Card {
    let split = |i: usize, seconds: u32| {
        let text = format!("{}:{:02}", seconds / 60, seconds % 60);
        WorkoutSplit::new(i.to_string(), 3600. / f64::from(seconds), text)
    };
    let measures = |km: f32, beat: i32| {
        [
            WorkoutMeasure::new("Distance", format!("{km:.2}"), "km"),
            WorkoutMeasure::new("Pace", "4:41", "/km"),
            WorkoutMeasure::new("Heart rate", (146 + beat % 5).to_string(), "bpm"),
            WorkoutMeasure::new("Energy", format!("{:.0}", km * 73.7), "kcal"),
        ]
    };
    let card = WorkoutCard::new("Evening run", 1476)
        .with_measures(measures(5.24, 0))
        .with_goal("of 8 km", 5.24 / 8.)
        .with_splits([
            split(1, 296),
            split(2, 288),
            split(3, 279),
            split(4, 291),
            split(5, 272),
        ]);
    on(card, move |c, now| {
        if let Some(b) = now.half {
            let km = 5.24 + now.own * 0.09;
            c.set_elapsed(1476 + (now.own * 25.) as u32);
            c.set_measures(measures(km, b));
            c.set_done(km / 8.);
        }
    })
}
fn breath() -> Card {
    let patterns = [
        BreathPattern::new("Calm", [4., 1., 6., 1.]),
        BreathPattern::new("Even", [5., 0., 5., 0.]),
    ];
    let mut card = BreathingGuide::new(patterns, 6);
    card.seek(12.);
    on(card, |c, now| {
        c.seek(12. + now.own * 2.6);
    })
}
fn water() -> Card {
    let litres = |v: f64| match v < 1000. {
        true => (format!("{v:.0}"), "ml".into()),
        false => (format!("{:.2}", v / 1000.), "L".into()),
    };
    let drinks = |n: i32| {
        let more = (0..n).map(|i| (590 + 45 * i as u16, 200.));
        [(440_u16, 200.)].into_iter().chain(more)
    };
    let card = WaterDay::new(2000.)
        .with_drinks(drinks(1))
        .with_amounts([200., 300., 500.])
        .with_format(litres);
    let mut had = 1;
    on(card, move |c, now| {
        if now.beat.is_some() && had < 11 {
            had += 1;
            c.set_drinks(drinks(had));
        }
    })
}
fn doses() -> Card {
    let card = DosesToday::new([
        MedicineDose::new(8 * 60, "Vitamin D", "1 tablet").with_taken(true),
        MedicineDose::new(8 * 60, "Iron", "1 capsule"),
        MedicineDose::new(13 * 60, "Vitamin C", "1 tablet"),
        MedicineDose::new(21 * 60, "Magnesium", "2 tablets"),
    ])
    .with_now(13 * 60 + 5);
    on(card, |c, now| {
        if let Some(b) = now.beat {
            let n = b as usize % 8;
            c.set_taken(1 + n % 3, n % 8 < 4);
        }
    })
}
fn warmth() -> Card {
    let values = [36.5, 36.7, 36.6, 37.6, 37.2, 36.9, 36.7].map(Some);
    let card = VitalReading::new("Temperature", 36.7, "°C")
        .with_usual(36.2, 37.1)
        .with_points(gallery::body::week(values))
        .with_color(1);
    on(card, |c, now| {
        if now.half.is_some() {
            let v = 36.6 + 0.9 * f64::from(wave(now.t, 3.75));
            c.set_value((v * 10.).round() / 10.);
        }
    })
}
fn steps() -> Card {
    let hours = [
        120_u32, 640, 1480, 310, 190, 260, 1720, 540, 230, 180, 420, 1130, 860, 1340, 990, 610,
    ];
    let card = StepsToday::new(10_000)
        .with_hours(6, hours.into_iter().take(5))
        .with_facts([
            ("Distance", "5.9", "km"),
            ("Floors", "12", ""),
            ("On the move", "1h 24m", ""),
        ]);
    on(card, move |c, now| {
        let far = 5. + now.own * 1.9;
        let day = hours.iter().enumerate().map_while(|(i, n)| {
            let k = (far - i as f32).clamp(0., 1.);
            (k > 0.).then_some((*n as f32 * k) as u32)
        });
        c.set_hours(6, day);
    })
}

fn thermostat() -> Card {
    let periods = [
        ClimatePeriod::new(390, 21., "Morning"),
        ClimatePeriod::new(540, 18.5, "Away"),
        ClimatePeriod::new(1020, 22.5, "Evening"),
        ClimatePeriod::new(1350, 17., "Night"),
    ];
    let card = Thermostat::new("Living room", 18.)
        .with_now(18.)
        .with_activity(ClimateActivity::Heating)
        .with_humidity(46)
        .with_fan(false)
        .with_plan(periods, 1105);
    on(card, |c, now| {
        let to = 16. + 10. * f64::from(wave(now.t, at(4.)));
        c.set_target((to * 2.).round() / 2.);
        c.set_now(Some(18. + f64::from(now.own) * 0.3));
    })
}
fn light(name: &str) -> Card {
    let scenes = [
        ("Dinner", 35., 2400.),
        ("Reading", 75., 3000.),
        ("Work", 100., 5000.),
    ];
    let scenes = scenes.map(|(name, level, k)| LightScene::new(name, level).with_kelvin(k));
    let start = if name == "light-hand" { 12. } else { 100. };
    let card = RoomLight::new("Dining table", start)
        .with_kelvin(3000., [2200., 6500.])
        .with_scenes(scenes)
        .with_on(true);
    let alone = name == "light";
    on(card, move |c, now| {
        if alone {
            let k = f64::from(wave(now.t, at(4.)));
            c.set_level(8. + 92. * k);
            c.set_kelvin(2400. + 2400. * k);
        }
    })
}
fn energy() -> Card {
    let day = gallery::home::a_day();
    let look = {
        let day = day.clone();
        move |own: f32| day[(13 + (own * 3.2) as usize).min(43)]
    };
    let (minute, now) = look(0.);
    let card = HomeEnergy::new("Birch House", now)
        .with_time(minute)
        .with_day(day);
    on(card, move |c, now| {
        let (minute, reading) = look(now.own);
        c.set_time(minute + ((now.own * 3.2).fract() * 30.) as u32);
        c.set_reading(reading);
    })
}
fn car() -> Card {
    let card = CarCharge::new("Family car", 24.)
        .with_plug(CarPlug::Charging)
        .with_power("11 kW")
        .with_range("98 km")
        .with_ready(400)
        .with_limit(100., [50., 100.]);
    on(card, |c, now| {
        let level = (24. + now.own * 9.).min(99.);
        c.set_level(f64::from(level));
        c.set_range(Some(format!("{:.0} km", level * 4.)));
    })
}
fn air() -> Card {
    let scale = [
        ("Good", 50.),
        ("Fair", 100.),
        ("Poor", 150.),
        ("Bad", 200.),
        ("Very bad", 300.),
    ];
    let card = AirQuality::new("Living room", 168.)
        .with_scale(scale.map(|(name, up_to)| AirBand::new(name, up_to)))
        .with_parts([
            AirPart::new("Fine dust", "61 µg/m³", 0.82),
            AirPart::new("Coarse dust", "94 µg/m³", 0.66),
            AirPart::new("Ozone", "71 ppb", 0.5),
            AirPart::new("CO₂", "640 ppm", 0.2),
        ])
        .with_purifier(true);
    on(card, |c, now| {
        c.set_value(f64::from((172. - 158. * wave(now.t, at(8.))).round()));
    })
}
fn washer() -> Card {
    let card = HomeAppliance::new(ApplianceKind::Washer, "Washer")
        .with_run(ApplianceRun::Running)
        .with_program([("Wash", 40.), ("Rinse", 22.), ("Spin", 14.)])
        .with_left(38.)
        .with_ready(1122)
        .with_fact("40°", "Cotton");
    on(card, |c, now| {
        c.set_left(f64::from((38. - now.own * 4.).max(1.)));
    })
}
fn lock() -> Card {
    let card = DoorLock::new("Front door", LockState::Unlocked)
        .with_since(1104)
        .with_log([
            LockEntry::new(1104, "Noor unlocked"),
            LockEntry::new(455, "Ada locked"),
        ]);
    on(card, |c, now| {
        if let Some(b) = now.beat {
            c.set_lock(match b % 4 {
                0 => LockState::Locking,
                1 => LockState::Locked,
                2 => LockState::Unlocking,
                _ => LockState::Unlocked,
            });
        }
    })
}
fn music() -> Card {
    let track = PlayingTrack::new("Low Tide", "Paper Harbour")
        .with_album("Slow Weather")
        .with_length(secs(235))
        .with_peaks(gallery::home::song());
    let card = NowPlaying::new(track)
        .with_playing(true)
        .with_position(secs(64))
        .with_liked(true);
    on(card, |c, now| {
        c.set_position(Duration::from_secs_f32(64. + now.own * 9.));
    })
}
fn batteries() -> Card {
    let all = |k: f64| {
        [
            DeviceBattery::new(DeviceShape::Laptop, "Laptop", (22. + 9. * k).min(100.))
                .with_charging(true),
            DeviceBattery::new(DeviceShape::Tablet, "Tablet", (91. - 4. * k).max(5.)),
            DeviceBattery::new(DeviceShape::Phone, "Phone", (30. + 7. * k).min(100.))
                .with_charging(true),
            DeviceBattery::new(DeviceShape::Watch, "Watch", (74. - 5. * k).max(5.)),
            DeviceBattery::new(DeviceShape::Earbuds, "Earbuds", (12. + 8. * k).min(100.)),
        ]
    };
    on(DeviceBatteries::new(all(0.)), move |c, now| {
        if let Some(h) = now.half {
            c.set_devices(all(f64::from(now.own)));
            if h % 4 == 0 {
                c.set_chosen(Some((h / 4) as usize % 5));
            }
        }
    })
}
fn timers() -> Card {
    let all = |gone: f32| {
        let left = |s: f32| Duration::from_secs_f32((s - gone * 14.).max(1.));
        [
            NamedTimer::new("Pasta", secs(600)).with_left(left(392.)),
            NamedTimer::new("Dough", secs(900)).with_left(left(690.)),
            NamedTimer::new("Tea", secs(240)).with_left(left(150.)),
            NamedTimer::new("Roast", secs(1200)).with_left(left(1100.)),
        ]
    };
    on(TimerCard::new(all(0.)), move |c, now| {
        c.set_timers(all(now.own));
    })
}
fn alarm() -> Card {
    let rings = NextAlarm::new(420, Duration::ZERO)
        .named("Work days")
        .then("Tue 7:00 AM");
    on(
        AlarmCard::new(rings).with_stage(AlarmStage::Ringing),
        |_, _| {},
    )
}
fn world(alone: bool) -> Card {
    on(gallery::time::places(), move |c, now| {
        if alone {
            c.set_shift((now.own * 2.6 * 3600.) as i64);
        }
    })
}
fn meeting() -> Card {
    let day = gallery::time::day([("Design review", 625, 685, "Harbor House")]);
    let card = NextMeeting::new(570, day).with_travel("Design review", secs(18 * 60));
    on(card, |c, now| {
        c.set_now((570. + now.own * 6.) as u16);
    })
}
fn ticker() -> Card {
    let card = TickerCard::new("Lantern Works", 84.2)
        .with_symbol("LNTN")
        .with_day(gallery::time::prices(84.2, 0.42, 700))
        .with_holding(12.);
    on(card, |c, now| {
        if let Some(h) = now.half {
            let x = now.own * 0.9;
            let step = [0.35, -0.3, 0.6, 0.1][h as usize % 4];
            let price = 85.4 + x * 0.55 + (x * 1.7).sin() * 0.9 + step;
            let minute = 705. + (now.own / BEAT * 2.).round() * 8.;
            c.push(minute.min(1050.) as u16, f64::from(price));
        }
    })
}
fn budget() -> Card {
    let words = BudgetWords {
        money: |v| format!("{}${:.0}", if v < 0. { "−" } else { "" }, v.abs()),
        ..BudgetWords::default()
    };
    let card = BudgetCard::new(1980., 12)
        .with_planned(50.)
        .with_bills([
            ComingBill::new("Rent", 620., 4),
            ComingBill::new("Phone", 24., 8),
        ])
        .with_words(words);
    on(card, |c, now| {
        if now.beat.is_some() {
            c.set_balance(f64::from((1980. - now.own * 95.).max(900.)).round(), 12);
        }
    })
}
fn countdown() -> Card {
    // The day that is `n` days before the island.
    let before = |n: u32| {
        let (month, day) = if n < 21 { (5, 21 - n) } else { (4, 51 - n) };
        SimpleDate {
            year: 2027,
            month,
            day: day as u8,
        }
    };
    let start = SimpleDate {
        year: 2027,
        month: 3,
        day: 20,
    };
    let day = BigDay::new("Island summer", before(0))
        .with_kind(BigDayKind::Holiday)
        .since(start);
    on(CountdownCard::new(before(43), [day]), move |c, now| {
        let gone = (now.own * 4.6) as u32;
        c.set_today(before(43 - gone.min(43)));
    })
}
fn score() -> Card {
    let at = |home, away| {
        MatchScore::new("2nd half", "Harbor", home, "Ridge", away).with_time_left(secs(1380))
    };
    let card = ScoreCard::new(at(0, 0)).with_progress(0.5).with_moments([
        MatchMoment::new(1, 0.13, "12'", "Ito"),
        MatchMoment::new(0, 0.42, "38'", "Moreau"),
    ]);
    let mut goals = [0, 0];
    on(card, move |c, now| {
        if let Some(b) = now.beat.filter(|b| b % 2 == 0) {
            goals[(b / 2) as usize % 3 / 2] += 1;
            c.set_score(at(goals[0], goals[1]));
        }
        c.set_progress((0.5 + now.own * 0.04).min(0.98));
    })
}

fn way() -> Card {
    on(gallery::travel::navigation(), |c, now| {
        let gone = 420. + now.own * 82.;
        c.set_progress(gone);
        let left = (c.route_length() - gone).max(0.);
        let minutes = (left / 180.).ceil().max(1.);
        let left = (left / 10.).round() * 10.;
        c.set_summary(
            format!("{minutes:.0} min"),
            format!("{left:.0} m  ·  {}", gallery::travel::clock(10, 42)),
        );
    })
}
fn speed() -> Card {
    let mut trace: Vec<f32> = [
        0., 4., 12., 21., 28., 31., 30., 26., 14., 3., 0., 0., 6., 17., 27., 34.,
    ]
    .into();
    on(gallery::travel::speed(), move |c, now| {
        let v = 48. + 40. * (now.t * std::f32::consts::TAU / at(4.)).sin();
        c.set_speed(v);
        if now.half.is_some() {
            trace.push(v);
            c.set_trace(trace.iter().copied());
        }
    })
}
fn flight() -> Card {
    on(gallery::travel::flight(), |c, now| {
        let k = (0.22 + now.own * 0.085).min(0.97);
        let left = ((1. - k) * 215.) as u32;
        let text = if left < 60 {
            format!("{left} min")
        } else {
            format!("{} h {:02} min", left / 60, left % 60)
        };
        c.set_headline(text, "until landing");
        c.set_progress(k);
    })
}
fn parcel() -> Card {
    on(gallery::travel::parcel(), |c, now| {
        let gone = 60. + now.own * 88.;
        c.set_progress(gone);
        let left = ((900. - gone) / 95.).ceil().max(1.);
        c.set_headline(
            format!("{left:.0} min"),
            format!("arrives {}", gallery::travel::clock(10, 42)),
        );
    })
}
fn compass(round: bool) -> Card {
    on(gallery::travel::compass(), move |c, now| {
        let turn = if round {
            heading(now.t)
        } else {
            70. * (now.t * 1.3).sin()
        };
        c.set_heading((312. + turn).rem_euclid(360.));
    })
}
fn track() -> Card {
    on(gallery::travel::run(), |c, now| {
        let far = (now.own * 1250.) % c.distance().max(1.);
        c.look_at(Some(far));
    })
}
fn weather(alone: bool) -> Card {
    on(gallery::travel::weather(7), move |c, now| {
        if let (true, Some(h)) = (alone, now.half) {
            c.look_at(Some((h as usize + 4) % 24));
        }
    })
}
fn bus() -> Card {
    on(gallery::travel::departures(0, false), |c, now| {
        c.set_now(624. + (now.own * 1.7).min(17.));
    })
}
