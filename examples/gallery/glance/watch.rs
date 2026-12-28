//! Live views with example readings. Operate the drawings directly.
use super::Make;
use rusty_gui::prelude::*;

fn radar() -> WeatherRadar {
    WeatherRadar::new(
        "Rain radar",
        (0..6).map(|step| RadarScan {
            time: format!("16:{:02}", step * 10),
            cells: [
                (-19, 9, 14, 18),
                (-11, 14, 9, 45),
                (-10, 4, 10, 23),
                (-3, 7, 6, 12),
                (22, -16, 7, 5),
            ]
            .map(|(east, north, radius, rate)| RainCell {
                east: east + step * 4,
                north: north - step * 2,
                radius,
                rate: rate * (6 - step as u16) / 6,
            })
            .into(),
        }),
    )
}
pub const SAMPLES: &[(&str, Make)] = &[
    ("aurora", |size, state| {
        Box::new(
            AuroraCard::new(
                "Aurora",
                [
                    ("23:00", 78, 84, 605),
                    ("00:00", 52, 48, 491),
                    ("01:00", 22, 7, 360),
                ]
                .map(|(time, kp_tenths, chance, wind)| AuroraForecast {
                    time: time.into(),
                    kp_tenths,
                    chance,
                    wind,
                }),
            )
            .with_clouds([14, 34, 62])
            .with_size(size)
            .with_state(state),
        )
    }),
    ("ski-area", |size, state| {
        Box::new(
            SkiArea::new(
                "Lift wait",
                [
                    ("Glacier", 138, Some(8), 42),
                    ("Summit", 172, None, 10),
                    ("Pines", 95, Some(3), 79),
                ]
                .map(|(name, snow, wait, position)| SkiLift {
                    name: name.into(),
                    snow,
                    wait,
                    position,
                }),
            )
            .with_size(size)
            .with_state(state),
        )
    }),
    ("golf-hole", |size, state| {
        Box::new(
            GolfHole::new(
                "To the pin",
                [
                    (7, 4, [125, 142, 164]),
                    (8, 3, [149, 154, 182]),
                    (9, 5, [87, 114, 118]),
                ]
                .map(|(hole, par, yards)| Approach { hole, par, yards }),
            )
            .with_clubs([
                ("PW", 115),
                ("9 iron", 130),
                ("8 iron", 145),
                ("7 iron", 160),
                ("6 iron", 175),
            ])
            .with_size(size)
            .with_state(state),
        )
    }),
    ("bee-hive", |size, state| {
        Box::new(
            BeeHive::new(
                "Hive honey",
                [
                    ("Clover", 14.5, 8, 36),
                    ("Orchard", 7.3, 4, 7),
                    ("Hill", 11.2, 6, 18),
                ]
                .map(|(colony, honey, occupied, traffic)| HiveCheck {
                    colony: colony.into(),
                    honey,
                    occupied,
                    traffic,
                    frames: 10,
                }),
            )
            .with_frames([
                [
                    "Honey", "Capped", "Brood", "Brood", "Eggs", "Brood", "Pollen", "Honey",
                    "Empty", "Empty",
                ],
                [
                    "Empty", "Empty", "Pollen", "Brood", "Brood", "Honey", "Empty", "Empty",
                    "Empty", "Empty",
                ],
                [
                    "Empty", "Honey", "Brood", "Brood", "Eggs", "Brood", "Pollen", "Empty",
                    "Empty", "Empty",
                ],
            ])
            .with_size(size)
            .with_state(state),
        )
    }),
    ("flight-horizon", |size, state| {
        Box::new(
            FlightHorizon::new(
                "Flight log",
                [
                    (24, 7, 6250, "09:12"),
                    (-12, 2, 6500, "09:14"),
                    (0, -4, 6200, "09:16"),
                ]
                .map(|(bank, pitch, feet, time)| Attitude {
                    bank,
                    pitch,
                    feet,
                    time: time.into(),
                }),
            )
            .with_size(size)
            .with_state(state),
        )
    }),
    ("exposure-meter", |size, state| {
        Box::new(
            ExposureMeter::new(
                "Light meter",
                [(2.8, 3), (4., 0), (5.6, -3), (8., -6)].map(|(aperture, thirds)| Exposure {
                    aperture,
                    thirds,
                    iso: 400,
                    shutter: "1/250 s".into(),
                }),
            )
            .with_histogram([
                1, 3, 5, 12, 24, 19, 28, 30, 21, 26, 31, 29, 18, 14, 17, 14, 11, 9, 15, 20, 16, 10,
                9, 11, 17, 14, 10, 6, 4, 3, 1, 1,
            ])
            .with_size(size)
            .with_state(state),
        )
    }),
    ("radio-dial", |size, state| {
        Box::new(
            RadioDial::new(
                "FM radio",
                [
                    (967, "Blue Hour", 89),
                    (998, "City News", 67),
                    (1043, "Field Notes", 96),
                ]
                .map(|(tenths_mhz, name, signal)| Station {
                    tenths_mhz,
                    name: name.into(),
                    signal,
                }),
            )
            .with_size(size)
            .with_state(state),
        )
    }),
    ("weather-radar", |size, state| {
        Box::new(radar().with_size(size).with_state(state))
    }),
    ("elevator", |size, state| {
        Box::new(
            ElevatorCard::new(
                "Elevators",
                [
                    ("Car A", 8, Some(12), 0),
                    ("Car B", 2, None, 95),
                    ("Car C", 16, Some(1), 0),
                ]
                .map(|(name, floor, next, opening)| LiftCar {
                    name: name.into(),
                    floor,
                    next,
                    opening,
                }),
            )
            .with_floors(1..=16)
            .with_simulated_arrival()
            .with_size(size)
            .with_state(state),
        )
    }),
    ("parcel-locker", |size, state| {
        Box::new(
            ParcelLocker::new(
                "Parcel locker",
                [
                    (1, 2, "North hall", "By 18:00"),
                    (2, 0, "West hall", "By 20:00"),
                    (0, 3, "South hall", "By 21:00"),
                ]
                .map(|(column, row, bank, until)| LockerPickup {
                    column,
                    row,
                    bank: bank.into(),
                    until: until.into(),
                }),
            )
            .with_simulated_pickup()
            .with_size(size)
            .with_state(state),
        )
    }),
    ("pinball", |size, state| {
        Box::new(
            PinballBoard::new(
                "Pinball",
                [
                    ("Ada", 1528300, 2, [true, false, true]),
                    ("Leo", 986240, 3, [false, true, false]),
                ]
                .map(|(player, points, ball, lit)| PinballScore {
                    player: player.into(),
                    points,
                    ball,
                    lit,
                }),
            )
            .with_size(size)
            .with_state(state),
        )
    }),
    ("dice-table", |size, state| {
        Box::new(
            DiceTable::new(
                "Last throws",
                [("Jo", 4, [5, 3]), ("Ari", 4, [6, 4]), ("Jo", 5, [1, 2])].map(
                    |(player, round, dice)| DiceThrow {
                        player: player.into(),
                        round,
                        dice,
                    },
                ),
            )
            .with_history(
                [("Ari", 3, [3, 4]), ("Jo", 3, [2, 6]), ("Ari", 2, [5, 5])].map(
                    |(player, round, dice)| DiceThrow {
                        player: player.into(),
                        round,
                        dice,
                    },
                ),
            )
            .with_size(size)
            .with_state(state),
        )
    }),
];
