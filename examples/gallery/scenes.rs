use rusty_gui::prelude::*;

pub fn weather(hour: usize) -> WeatherPanel {
    let mut panel = WeatherPanel::new((0..24).map(|i| {
        let sky = match i {
            6 => Sky::Fog,
            7 => Sky::Snow,
            9 => Sky::Rain,
            10 => Sky::Thunderstorm,
            11 => Sky::Cloudy,
            13 | 15 | 18 => Sky::PartlyCloudy,
            _ => Sky::Clear,
        };
        let temp = [
            3, 3, 2, 2, 1, 1, 0, 0, 3, 6, 8, 10, 13, 16, 18, 19, 19, 18, 15, 12, 11, 9, 7, 6,
        ][usize::from(i)];
        Forecast::new("Aster Vale", i, temp, sky).with_range(0., 19.)
    }));
    panel.select(hour);
    panel
}
#[allow(clippy::type_complexity)]
pub const SAMPLES: &[(&str, fn() -> Box<dyn Widget>)] = &[
    ("weather", || Box::new(weather(17))),
    ("clock", || {
        Box::new(WorldClock::new(
            [("Fern Bay", 0), ("North Tor", 19800), ("Lune", -28800)].map(|(name, offset)| {
                LocalClock::new(
                    name,
                    &rusty_gui::civil::TimeZone::fixed(offset),
                    1_800_007_800,
                )
            }),
        ))
    }),
    ("daylight", || {
        Box::new(DaylightPanel::new([
            SunDay::new("Today", 351, 1162, 637),
            SunDay::new("Tomorrow", 348, 1164, None),
            SunDay::new("Friday", 347, 1166, None),
        ]))
    }),
    ("tide", || {
        Box::new(TideChart::new([
            TideLeg::new("Gull Sound", 430, 42, 815, 326),
            TideLeg::new("Gull Sound", 815, 326, 1179, 62),
            TideLeg::new("Gull Sound", 1179, 62, 112, 312),
        ]))
    }),
    ("garden", || {
        Box::new(HabitGarden::new([
            HabitWeek::new("Reading", [24, 9, 0, 16, 17, 21, 0], 15)
                .with_unit("min")
                .with_first_weekday(1)
                .through_today(),
            HabitWeek::new("Walking", [12, 20, 30, 41, 15, 8, 30], 30)
                .with_unit("min")
                .with_first_weekday(1)
                .through_today(),
            HabitWeek::new("Piano practice", [5, 10, 12, 13, 14, 19, 22], 10)
                .with_unit("min")
                .with_first_weekday(1)
                .through_today(),
        ]))
    }),
    ("episode", || {
        Box::new({
            use std::time::Duration;
            let seconds = Duration::from_secs;
            let peaks = (0..128)
                .map(|i| 0.12 + (i as f32 * 0.21).sin().abs() * ((i * 41 % 97) as f32 / 110.))
                .collect();
            let mut track = SoundTrack::new(peaks, seconds(1800));
            track.set_position(seconds(456));
            track.with_chapters(
                "The hidden orchard",
                [
                    Chapter::new(seconds(0), "The old map"),
                    Chapter::new(seconds(320), "A gate in the hedge"),
                    Chapter::new(seconds(940), "First harvest"),
                ],
            )
        })
    }),
];
