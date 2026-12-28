//! Live views with example readings. Scrub the strip under the picture.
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
                rate,
            })
            .into(),
        }),
    )
}
pub const SAMPLES: &[(&str, Make)] = &[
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
];
