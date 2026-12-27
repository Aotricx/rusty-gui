use super::Make;
use rusty_gui::prelude::*;
use std::time::Duration;

fn thermostat(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let mut card = Thermostat::new("Living room", 22.5)
        .with_now(19.5)
        .with_activity(ClimateActivity::Heating)
        .with_humidity(46)
        .with_fan(false)
        .with_plan(
            [
                ClimatePeriod::new(390, 21., "Morning"),
                ClimatePeriod::new(540, 18.5, "Away"),
                ClimatePeriod::new(1020, 22.5, "Evening"),
                ClimatePeriod::new(1350, 17., "Night"),
            ],
            1105,
        )
        .with_size(size);
    if !state.is_live() {
        card = card.with_activity(ClimateActivity::Idle);
    }
    Box::new(card.with_state(state))
}

fn cooling(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let live = state.is_live();
    let card = Thermostat::new("Studio", 71.)
        .with_range(60., 86., 1.)
        .with_now(77.)
        .with_mode(ClimateMode::Cool)
        .with_activity(ClimateActivity::Cooling)
        .with_humidity(58)
        .with_fan(true)
        .with_plan(
            [
                ClimatePeriod::new(420, 71., "Day"),
                ClimatePeriod::new(1260, 76., "Night"),
            ],
            840,
        )
        .with_size(size);
    // Beside the live ones: switched off, which shows what is measured.
    if live {
        Box::new(card)
    } else {
        Box::new(card.with_mode(ClimateMode::Off))
    }
}

fn lamp(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    // Beside the live ones: switched off.
    let on = state.is_live();
    let scenes = [
        ("Dinner", 35., 2400.),
        ("Reading", 75., 3000.),
        ("Work", 100., 5000.),
    ];
    let scenes = scenes.map(|(name, level, k)| LightScene::new(name, level).with_kelvin(k));
    Box::new(
        RoomLight::new("Dining table", 75.)
            .with_kelvin(3000., [2200., 6500.])
            .with_scenes(scenes)
            .with_on(on)
            .with_size(size),
    )
}

/// A clear day in spring, as a house with panels and a battery lives through it.
pub fn a_day() -> Vec<(u32, EnergyReading)> {
    let mut level: f64 = 34.;
    (0..48)
        .map(|i| {
            let hour = f64::from(i) * 0.5;
            let sun = ((hour - 6.5) / 13. * std::f64::consts::PI).sin().max(0.);
            let sun = if (6.5..19.5).contains(&hour) {
                5.4 * sun.powf(1.3)
            } else {
                0.
            };
            let near = |at: f64, wide: f64| (-((hour - at) / wide).powi(2)).exp();
            let house = 0.35 + 1.5 * near(7.5, 1.1) + 0.7 * near(12.5, 1.) + 2.3 * near(19.2, 1.9);
            let left = sun - house;
            let battery = if left > 0. && level < 100. {
                left.min(2.4)
            } else if left < 0. && level > 12. {
                left.max(-2.2)
            } else {
                0.
            };
            level = (level + battery * 0.5 / 13.5 * 100.).clamp(0., 100.);
            let now = EnergyReading::new(house)
                .with_solar(sun)
                .with_battery(level, battery)
                .with_grid(battery - left);
            (i * 30, now)
        })
        .collect()
}
fn energy_at(minute: u32, size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let day = a_day();
    let now = day[(minute / 30) as usize].1;
    Box::new(
        HomeEnergy::new("Birch House", now)
            .with_time(minute)
            .with_day(day)
            .with_size(size)
            .with_state(state),
    )
}
fn energy(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    energy_at(630, size, state)
}
fn evening(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    energy_at(1240, size, state)
}

fn car(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    // Beside the live ones: full, and the cable still in.
    let plug = if state.is_live() {
        CarPlug::Charging
    } else {
        CarPlug::Waiting
    };
    let level = if state.is_live() { 62. } else { 80. };
    Box::new(
        CarCharge::new("Family car", level)
            .with_plug(plug)
            .with_power("11 kW")
            .with_range("248 km")
            .with_ready(400)
            .with_limit(80., [50., 100.])
            .with_size(size),
    )
}
fn low_car(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        CarCharge::new("Small car", 11.)
            .with_range("41 km")
            .with_limit(100., [50., 100.])
            .with_size(size)
            .with_state(state),
    )
}

fn air_at(value: f64, size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let bad = value > 100.;
    let parts = if bad {
        [
            AirPart::new("Fine dust", "61 µg/m³", 0.82),
            AirPart::new("Coarse dust", "94 µg/m³", 0.66),
            AirPart::new("Ozone", "71 ppb", 0.5),
            AirPart::new("CO₂", "640 ppm", 0.2),
        ]
    } else {
        [
            AirPart::new("Fine dust", "5 µg/m³", 0.12),
            AirPart::new("Coarse dust", "11 µg/m³", 0.1),
            AirPart::new("Ozone", "24 ppb", 0.24),
            AirPart::new("CO₂", "980 ppm", 0.44),
        ]
    };
    let scale = [
        ("Good", 50.),
        ("Fair", 100.),
        ("Poor", 150.),
        ("Bad", 200.),
        ("Very bad", 300.),
    ];
    Box::new(
        AirQuality::new(if bad { "Living room" } else { "Bedroom" }, value)
            .with_scale(scale.map(|(name, up_to)| AirBand::new(name, up_to)))
            .with_parts(parts)
            .with_advice(if bad {
                "Keep windows closed"
            } else {
                "Air the room soon"
            })
            .with_purifier(bad)
            .with_size(size)
            .with_state(state),
    )
}
fn air(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    air_at(32., size, state)
}
fn haze(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    air_at(168., size, state)
}

fn washer(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        HomeAppliance::new(ApplianceKind::Washer, "Washer")
            .with_run(ApplianceRun::Running)
            .with_program([("Wash", 40.), ("Rinse", 22.), ("Spin", 14.)])
            .with_left(28.)
            .with_ready(1122)
            .with_fact("40°", "Cotton")
            .with_size(size)
            .with_state(state),
    )
}
fn oven(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    // Beside the live ones: done.
    let run = if state.is_live() {
        ApplianceRun::Running
    } else {
        ApplianceRun::Done
    };
    Box::new(
        HomeAppliance::new(ApplianceKind::Oven, "Oven")
            .with_run(run)
            .with_program([("Heat up", 10.), ("Bake", 35.)])
            .with_left(18.)
            .with_ready(1122)
            .with_fact("200°", "Top and bottom")
            .with_more_time(5.)
            .with_size(size),
    )
}

fn locked(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        DoorLock::new("Front door", LockState::Locked)
            .with_since(1362)
            .with_log([
                LockEntry::new(1362, "Ada locked"),
                LockEntry::new(1104, "Noor unlocked"),
            ])
            .with_size(size)
            .with_state(state),
    )
}
fn unlocked(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    // Beside the live ones: the door stands open.
    Box::new(
        DoorLock::new("Garden door", LockState::Unlocked)
            .with_open(!state.is_live())
            .with_since(1104)
            .with_log([
                LockEntry::new(1104, "Noor unlocked"),
                LockEntry::new(455, "Ada locked"),
            ])
            .with_size(size),
    )
}

/// How loud a song is that begins quietly, has two loud parts and fades out.
pub fn song() -> impl Iterator<Item = f32> {
    (0..120).map(|i| {
        let x = i as f32 / 120.;
        let part = match i {
            0..=17 => 0.3 + x * 1.2,
            18..=43 => 0.58,
            44..=63 => 0.92,
            64..=79 => 0.46,
            80..=107 => 0.98,
            _ => 0.6 - (x - 0.9) * 4.6,
        };
        let beat = 0.62 + 0.38 * ((i * 7919 % 101) as f32 / 100.);
        (part * beat).clamp(0.05, 1.)
    })
}
fn music(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    // Beside the live ones: it waits.
    let track = PlayingTrack::new("Low Tide", "Paper Harbour")
        .with_album("Slow Weather")
        .with_length(Duration::from_secs(235))
        .with_peaks(song());
    Box::new(
        NowPlaying::new(track)
            .with_playing(state.is_live())
            .with_position(Duration::from_secs(84))
            .with_liked(true)
            .with_size(size),
    )
}
fn radio(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let track = PlayingTrack::new("Evening on the Coast", "Radio Lantern");
    Box::new(
        NowPlaying::new(track)
            .with_playing(true)
            .with_position(Duration::from_secs(1284))
            .with_size(size)
            .with_state(state),
    )
}

fn batteries(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        DeviceBatteries::new([
            DeviceBattery::new(DeviceShape::Laptop, "Laptop", 64.)
                .with_charging(true)
                .with_note("Full at 7:10 PM"),
            DeviceBattery::new(DeviceShape::Tablet, "Tablet", 91.),
            DeviceBattery::new(DeviceShape::Phone, "Phone", 38.).with_note("Until tonight"),
            DeviceBattery::new(DeviceShape::Watch, "Watch", 12.).with_note("About 1 hour"),
            DeviceBattery::new(DeviceShape::Earbuds, "Earbuds", 77.).with_away("2 h ago"),
        ])
        .with_size(size)
        .with_state(state),
    )
}
fn desk(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    Box::new(
        DeviceBatteries::new([
            DeviceBattery::new(DeviceShape::Speaker, "Speaker", 100.),
            DeviceBattery::new(DeviceShape::Keyboard, "Keyboard", 57.),
            DeviceBattery::new(DeviceShape::Mouse, "Mouse", 23.),
            DeviceBattery::new(DeviceShape::Headphones, "Headset", 8.).with_charging(true),
            DeviceBattery::new(DeviceShape::Other, "Power bank", None),
            DeviceBattery::new(DeviceShape::Phone, "Phone", 88.),
        ])
        .with_size(size)
        .with_state(state),
    )
}

fn espresso(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let recipes = [("Ristretto", 24.), ("Espresso", 36.), ("Lungo", 60.)];
    let recipes = recipes.map(|(name, grams)| ShotRecipe::new(name, grams));
    Box::new(
        EspressoShot::new("Coffee bar", recipes)
            .with_recipe(1)
            .with_stage(EspressoStage::Brewing)
            .with_shot(18., 22.8)
            .with_pressure(9.1)
            .with_water("93°")
            .with_size(size)
            .with_state(state),
    )
}
/// A full cup, and beside it a machine that wants water.
fn espresso_done(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let stage = match (state.is_live(), size) {
        (false, _) => EspressoStage::Fault("Fill the tank".into()),
        (_, GlanceSize::Medium) => EspressoStage::Heating(0.7),
        _ => EspressoStage::Done,
    };
    let recipes = [("Ristretto", 24.), ("Espresso", 36.), ("Lungo", 60.)];
    let recipes = recipes.map(|(name, grams)| ShotRecipe::new(name, grams));
    Box::new(
        EspressoShot::new("Coffee bar", recipes)
            .with_recipe(1)
            .with_stage(stage)
            .with_shot(27., 36.2)
            .with_water("93°")
            .with_size(size),
    )
}

pub fn robot(stage: VacuumStage) -> RobotVacuum {
    // It goes up and down in the living room, and did the kitchen before.
    let mut way = vec![
        Point::new(0.4, 5.6),
        Point::new(0.4, 3.4),
        Point::new(2., 3.2),
    ];
    for i in 0..8 {
        let y = 2.7 - i as f32 * 0.34;
        let (a, b) = if i % 2 == 0 { (3.6, 0.3) } else { (0.3, 3.6) };
        way.extend([Point::new(a, y), Point::new(b, y)]);
    }
    way.extend([Point::new(3.6, 1.5), Point::new(4.3, 1.5)]);
    for i in 0..5 {
        let x = 4.4 + i as f32 * 0.34;
        let (a, b) = if i % 2 == 0 { (0.35, 4.6) } else { (4.6, 0.35) };
        way.extend([Point::new(x, a), Point::new(x, b)]);
    }
    way.extend([Point::new(6.1, 4.6), Point::new(6.1, 2.2)]);
    RobotVacuum::new(
        "Robot",
        [
            CleanRoom::new("Kitchen", Rect::new(0., 0., 4., 3.)),
            CleanRoom::new("Living room", Rect::new(4., 0., 5., 5.)),
            CleanRoom::new("Hall", Rect::new(0., 3., 4., 3.)),
            CleanRoom::new("Bath", Rect::new(4., 5., 2.4, 1.)),
            CleanRoom::new("Study", Rect::new(6.4, 5., 2.6, 1.)),
        ],
    )
    .with_doors([
        Point::new(2., 3.),
        Point::new(4., 1.5),
        Point::new(4., 4.),
        Point::new(5.2, 5.),
        Point::new(7.7, 5.),
    ])
    .with_dock(Point::new(0.4, 5.6))
    .with_way(way)
    .with_done(21., 26)
    .with_battery(68.)
    .with_stage(stage)
}
fn vacuum(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let robot = robot(VacuumStage::Cleaning);
    Box::new(robot.with_size(size).with_state(state))
}
/// At its dock, and beside it one that needs help.
fn vacuum_docked(size: GlanceSize, state: GlanceState) -> Box<dyn Widget> {
    let robot = match state.is_live() {
        true => robot(VacuumStage::Docked)
            .with_way([])
            .with_battery(100.)
            .with_chosen([0, 2]),
        false => robot(VacuumStage::Fault("Stuck".into())),
    };
    Box::new(robot.with_size(size))
}

/// Subject and card.
pub const SAMPLES: &[(&str, Make)] = &[
    ("thermostat", thermostat),
    ("cooling", cooling),
    ("light", lamp),
    ("energy", energy),
    ("evening", evening),
    ("car", car),
    ("low-car", low_car),
    ("air", air),
    ("haze", haze),
    ("washer", washer),
    ("oven", oven),
    ("locked", locked),
    ("unlocked", unlocked),
    ("music", music),
    ("radio", radio),
    ("batteries", batteries),
    ("desk", desk),
    ("vacuum", vacuum),
    ("vacuum-docked", vacuum_docked),
    ("espresso", espresso),
    ("espresso-done", espresso_done),
];
