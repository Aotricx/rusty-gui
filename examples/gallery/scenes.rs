use rusty_gui::{prelude::*, scene::ImageData};
use std::sync::Arc;

#[path = "trip.rs"]
mod trip;

type Sample = (&'static str, fn() -> Box<dyn Widget>);
pub const SAMPLES: &[Sample] = &[("trip", trip::make)];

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
// The individual examples are used by the docs shots and standalone window.
#[allow(dead_code)]
pub const WIDGETS: &[Sample] = &[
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
    ("photo", photo_edits),
    ("seats", || {
        Box::new({
            let mut coach = coach();
            coach.select(["8C", "8D"]);
            coach
        })
    }),
    ("hall", || Box::new(hall())),
    ("score", || {
        Box::new(Scoreboard::new([MatchScore::from_periods(
            "Q3",
            "Kites",
            "Finches",
            [("Q1", 21, 23), ("Q2", 28, 19), ("Q3", 23, 22)],
        )
        .with_time_left(std::time::Duration::from_secs(252))]))
    }),
];

/// A small cinema: a short front row, two aisles and a cross-aisle.
pub fn hall() -> SeatPicker {
    let row = |(letter, edge): (char, usize)| {
        if edge > 3 {
            return Vec::new();
        }
        // Columns: three by the wall, an aisle, six, an aisle, three.
        (0..14)
            .map(|col| {
                let number = if col < 4 { col + 1 } else { col };
                let number = if col < 11 { number } else { col - 1 };
                if col == 3 || col == 10 || col < edge || col >= 14 - edge {
                    String::new()
                } else {
                    format!("{letter}{number}")
                }
            })
            .collect()
    };
    let mut hall = SeatPicker::new(
        "Screen 2  ·  19:30",
        [
            ('A', 2),
            ('B', 1),
            ('C', 0),
            ('D', 0),
            (' ', 4),
            ('E', 0),
            ('F', 0),
        ]
        .map(row),
    )
    .with_front("Screen")
    .with_party_size(2);
    hall.set_taken([
        "A5", "A6", "B3", "C1", "C2", "C7", "C8", "D4", "D5", "D6", "E9", "E10", "F6", "F7", "F12",
    ]);
    hall.select(["D7", "D8"]);
    hall
}

fn coach() -> SeatPicker {
    let mut coach = SeatPicker::new(
        "Coach 4",
        [
            ["6A", "6B", "6C", "6D"],
            ["7A", "7B", "7C", "7D"],
            ["8A", "8B", "8C", "8D"],
            ["9A", "9B", "9C", "9D"],
        ],
    )
    .with_party_size(2)
    .with_details((6..=9).flat_map(|row| {
        ["A", "B", "C", "D"]
            .map(move |seat| (format!("{row}{seat}"), if row == 6 { "$24" } else { "$18" }))
    }));
    coach.set_taken(["6A", "6D", "7C", "9A", "9B"]);
    coach
}

// An original print with several colour treatments. The widget accepts any
// shared pictures and never computes these treatments itself.
fn photo_edits() -> Box<dyn Widget> {
    match collection() {
        Some((picker, _)) => Box::new(picker),
        None => Box::new(Text::new("No original")),
    }
}

fn collection() -> Option<(PhotoPicker, Vec<Arc<ImageData>>)> {
    let print = |sky: usize, water: usize, warm: usize, strength: f32| {
        let t = Theme::default_light();
        let (paper, ink) = (t.palette.surface, t.palette.text);
        let tone = |index| paper.mix(data_color(&t, index), strength);
        let (sky, sea, sun) = (tone(sky), tone(water), tone(warm));
        let mut pix = Pixmap::new(480, 250, 2.);
        let mut c = pix.canvas();
        for y in 0..250 {
            let k = y as f32;
            c.fill_rect(
                Rect::new(0., k, 480., 1.),
                if y < 156 {
                    sky.mix(paper.mix(sun, 0.4), k / 156.)
                } else {
                    sea.mix(ink, (k - 156.) / 168.)
                },
            );
        }
        c.fill_circle(Point::new(341., 95.), 42., sun.mix(paper, 0.45));
        for i in 0..3 {
            let q = i as f32;
            let mut ridge = vec![Point::new(0., 156.)];
            for x in 0..=240 {
                let x = x as f32 * 2.;
                let y = 104.
                    + q * 19.
                    + (x * 0.019 + q).sin() * 14.
                    + (x * 0.05 + q * 2.).cos() * 5.
                    + (x * 0.13).sin() * 1.5;
                ridge.push(Point::new(x, y.min(156.)));
            }
            ridge.push(Point::new(480., 156.));
            c.fill_polygon(&ridge, sky.mix(ink, 0.2 + q * 0.28));
        }
        for i in 0..190 {
            let x = ((i * 191 + i * i * 31) % 480) as f32;
            let y = 157. + ((i * 37 + i * i * 7) % 94) as f32;
            let len = 3. + (i * 17 % 25) as f32;
            let color = if (x - 337.).abs() < 42. {
                sun.mix(paper, 0.45)
            } else {
                paper
            };
            c.draw_line(
                Point::new(x, y),
                Point::new(x + len, y),
                1.,
                color.with_alpha(if (x - 337.).abs() < 42. { 0.82 } else { 0.26 }),
            );
        }
        for (x, y, z) in [(110., 174., 0.38), (302., 198., 1.)] {
            let pt = |a: f32, b: f32| Point::new(x + a * z, y + b * z);
            c.fill_polygon(
                &[pt(-40., 0.), pt(33., 0.), pt(24., 10.), pt(-29., 10.)],
                ink,
            );
            c.draw_line(pt(0., 0.), pt(0., -100.), 1.5, ink);
            c.fill_polygon(
                &[pt(-3., -98.), pt(-3., -5.), pt(-40., -5.)],
                paper.mix(sun, 0.15),
            );
            c.fill_polygon(&[pt(3., -76.), pt(33., -5.), pt(3., -5.)], paper);
            for j in 0..7 {
                let dy = 13. + j as f32 * 3.;
                c.draw_line(
                    pt(-25. + dy * 0.5, dy),
                    pt(22. - dy * 0.4, dy),
                    1.5,
                    ink.with_alpha(0.55),
                );
            }
        }
        rusty_gui::scene::ImageData::new(pix.width, pix.height, pix.data).map(Arc::new)
    };
    let raw = print(0, 0, 1, 0.3)?;
    let mut covers = Vec::new();
    let edits = [
        ("Lagoon", 0, 2, 1),
        ("Orchid", 6, 4, 1),
        ("Copper", 1, 7, 4),
        ("Dusk", 4, 6, 7),
        ("Frost", 2, 0, 6),
        ("Moss", 5, 2, 1),
    ]
    .into_iter()
    .filter_map(|(name, a, b, c)| {
        let cover = print(a, b, c, 0.95)?;
        covers.push(cover.clone());
        Some(PhotoEdit::new(name, cover))
    });
    let picker = PhotoPicker::new(raw, edits);
    Some((picker, covers))
}
