use super::Make;
use rusty_gui::prelude::*;

/// Subject and card.
pub const SAMPLES: &[(&str, Make)] = &[
    ("navigation", |size, state| {
        Box::new(navigation().with_size(size).with_state(state))
    }),
    ("speed", |size, state| {
        Box::new(speed().with_size(size).with_state(state))
    }),
    ("flight", |size, state| {
        Box::new(flight().with_size(size).with_state(state))
    }),
    ("arrival", |size, state| {
        Box::new(parcel().with_size(size).with_state(state))
    }),
    ("compass", |size, state| {
        Box::new(compass().with_size(size).with_state(state))
    }),
    ("track", |size, state| {
        Box::new(run().with_size(size).with_state(state))
    }),
    ("forecast", |size, state| {
        Box::new(weather(16).with_size(size).with_state(state))
    }),
    ("departure", |size, state| {
        Box::new(departures(0, false).with_size(size).with_state(state))
    }),
    ("train", |size, state| {
        Box::new(train().with_size(size).with_state(state))
    }),
    ("hike", |size, state| {
        Box::new(hike().with_size(size).with_state(state))
    }),
];

/// Moments that a picture of the board does not show, for a look at them.
#[allow(dead_code)]
pub const MOMENTS: &[(&str, Make)] = &[
    ("heading", |size, state| {
        let card = navigation().with_heading_up(true).with_progress(790.);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("preview", |size, state| {
        let mut card = navigation().with_size(size).with_state(state);
        card.set_preview(Some(5));
        Box::new(card)
    }),
    ("fast", |size, state| {
        let card = speed().with_speed(58.);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("night", |size, state| {
        Box::new(weather(23).with_size(size).with_state(state))
    }),
    ("late", |size, state| {
        let card = departures(7, false);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("moved", |size, state| {
        let to = LineDeparture::new("7", "Harbor", 10 * 60 + 42).with_platform("Stand D");
        let next = LineDeparture::new("12", "North Tor", 10 * 60 + 51);
        let card = DepartureCard::new(624., 6., [to.with_platform_change(true), next]);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("plain", |size, state| {
        let all = [42, 51, 62, 82].map(|m| LineDeparture::new("7", "Harbor", 600 + m));
        let card = DepartureCard::new(624., 6., all);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("missed", |size, state| {
        let mut card = departures(0, true);
        card.set_now(10. * 60. + 27.5);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("close", |size, state| {
        let mut card = departures(0, false);
        card.set_now(10. * 60. + 37.5);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("walking", |size, state| {
        let mut card = departures(0, false);
        card.set_on_my_way(true);
        card.set_now(10. * 60. + 36.2);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("midnight", |size, state| {
        let last = LineDeparture::new("N3", "Old Mill", 24 * 60 + 14).with_last(true);
        let card = DepartureCard::new(24. * 60. + 7.5, 6., [last.with_platform("Stand A")]);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("over", |size, state| {
        let last = LineDeparture::new("N3", "Old Mill", 24 * 60 + 14).with_last(true);
        let card = DepartureCard::new(24. * 60. + 11., 6., [last]);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("later", |size, state| {
        let mut card = weather(16);
        card.look_at(Some(3));
        Box::new(card.with_size(size).with_state(state))
    }),
    ("snow", |size, state| {
        let hours = [(8, -3., Sky::Snow), (9, -2., Sky::Snow), (10, 0., Sky::Fog)];
        let hours = hours.map(|(h, v, sky)| Forecast::new("High Fell", h, v, sky));
        Box::new(WeatherCard::new(hours).with_size(size).with_state(state))
    }),
    ("place", |size, state| {
        let mut card = run().with_view(60.);
        card.look_at(Some(3100.));
        Box::new(card.with_size(size).with_state(state))
    }),
    ("hold", |size, state| {
        let mut card = compass().with_size(size).with_state(state);
        card.set_held(Some(330.));
        Box::new(card)
    }),
    ("bearing", |size, state| {
        let card = CompassCard::new(96.).with_position("840 m above the sea");
        Box::new(card.with_size(size).with_state(state))
    }),
    ("meal", |size, state| {
        let card = parcel()
            .with_vehicle(ArrivalVehicle::Other)
            .with_progress(560.);
        let card = card
            .with_title("Your meal")
            .with_headline("4 min", format!("arrives {}", clock(10, 38)));
        let card = card.with_person("Kim", "By bicycle");
        let card = card.with_stages(["Ordered", "Cooking", "On its way", "Here"], 2);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("ride", |size, state| {
        let card = parcel()
            .with_vehicle(ArrivalVehicle::Car)
            .with_progress(760.);
        let card = card
            .with_title("Your ride")
            .with_headline("2 min", format!("pickup {}", clock(10, 36)));
        let card = card.with_stages(["Booked", "Coming", "Here"], 1);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("gate", |size, state| {
        let card = flight()
            .with_progress(0.)
            .with_reminder("Tell me when boarding starts", true);
        let card = card.with_headline("24 min", "until boarding");
        Box::new(card.with_size(size).with_state(state))
    }),
    ("arrived", |size, state| {
        let card = navigation().with_progress(5000.);
        let card = card
            .with_summary("Trip 7 min", format!("1.6 km  ·  until {}", clock(10, 46)))
            .with_speed("0", "km/h");
        Box::new(card.with_size(size).with_state(state))
    }),
    ("missing", |size, _| {
        let none = GlanceState::Missing("No position yet".into());
        let card = navigation().with_summary("Harbor Hall", "");
        Box::new(card.with_size(size).with_state(none))
    }),
    ("metro", |size, state| {
        Box::new(metro().with_size(size).with_state(state))
    }),
    ("station", |size, state| {
        let card = metro().with_at(2.).with_stage(RideStage::Standing);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("halt", |size, state| {
        let words = "Waiting for a green signal".into();
        let card = train().with_stage(RideStage::Held(words)).with_delay(6);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("platform", |size, state| {
        let card = train()
            .with_at(4.)
            .with_now(867)
            .with_stage(RideStage::Standing);
        Box::new(card.with_size(size).with_state(state))
    }),
    ("storm", |size, state| {
        let card = hike().with_walked(9.4).with_warning("Storm from 3 PM");
        Box::new(card.with_size(size).with_state(state))
    }),
    ("ahead", |size, state| {
        let mut card = hike().with_size(size).with_state(state);
        card.set_looked_at(Some(10.6));
        Box::new(card)
    }),
    ("valley", |size, state| {
        let card = hike().with_walked(14.2);
        Box::new(card.with_size(size).with_state(state))
    }),
];

fn points(all: &[(f32, f32)]) -> Vec<Point> {
    all.iter().map(|&(x, y)| Point::new(x, y)).collect()
}

/// A few blocks of an invented town, in meters.
pub fn town() -> StreetMap {
    let mut streets = Vec::new();
    let avenues = [
        ("Quill Street", -360.),
        ("Tansy Street", -240.),
        ("Maple Street", -120.),
        ("Elm Street", 0.),
        ("Pine Street", 118.),
        ("Wren Street", 240.),
        ("Harbor Street", 372.),
    ];
    for (name, x) in avenues {
        streets.push(MapStreet::new(name, points(&[(x, -620.), (x, 560.)])).with_width(22.));
    }
    let across = [
        ("North Row", -480.),
        ("Mill Lane", -372.),
        ("Lantern Way", -246.),
        ("Oak Avenue", -120.),
        ("Copper Lane", 6.),
        ("Fern Lane", 126.),
        ("Orchard Row", 250.),
        ("South Row", 372.),
    ];
    for (name, y) in across {
        let width = if name == "Oak Avenue" { 26. } else { 20. };
        streets.push(MapStreet::new(name, points(&[(-520., y), (560., y)])).with_width(width));
    }
    let mut map = StreetMap::new(streets);
    // Houses stand in the corners of the blocks, never twice the same way.
    for (i, pair) in avenues.windows(2).enumerate() {
        for (j, rows) in across.windows(2).enumerate() {
            let (x, y) = (pair[0].1 + 11., rows[0].1 + 11.);
            let (w, h) = (pair[1].1 - pair[0].1 - 22., rows[1].1 - rows[0].1 - 22.);
            let block = |x0: f32, y0: f32, x1: f32, y1: f32| {
                let (a, b) = (x + w * x0, y + h * y0);
                let (c, d) = (x + w * x1, y + h * y1);
                points(&[(a, b), (c, b), (c, d), (a, d)])
            };
            match (i * 3 + j * 5) % 7 {
                0 => map = map.with_ground(MapGround::Park, block(0., 0., 1., 1.)),
                1 | 4 => {
                    map = map
                        .with_ground(MapGround::Building, block(0.1, 0.1, 0.5, 0.86))
                        .with_ground(MapGround::Building, block(0.62, 0.1, 0.9, 0.46));
                }
                2 | 5 => map = map.with_ground(MapGround::Building, block(0.12, 0.12, 0.88, 0.44)),
                _ => {
                    map = map
                        .with_ground(MapGround::Building, block(0.1, 0.54, 0.44, 0.9))
                        .with_ground(MapGround::Building, block(0.56, 0.12, 0.88, 0.9));
                }
            }
        }
    }
    map
}

pub fn navigation() -> Navigation {
    let route = points(&[
        (-240., 372.),
        (-240., 126.),
        (0., 126.),
        (0., -120.),
        (240., -120.),
        (240., -372.),
        (330., -372.),
    ]);
    Navigation::new(town(), route)
        .with_steps([
            RouteStep::new(1, RouteTurn::Right, "Turn right").with_street("Fern Lane"),
            RouteStep::new(2, RouteTurn::Left, "Turn left").with_street("Elm Street"),
            RouteStep::new(3, RouteTurn::Right, "Turn right").with_street("Oak Avenue"),
            RouteStep::new(4, RouteTurn::Left, "Turn left").with_street("Wren Street"),
            RouteStep::new(5, RouteTurn::Right, "Turn right").with_street("Mill Lane"),
            RouteStep::new(6, RouteTurn::Arrive, "Arrive").with_street("Harbor Hall"),
        ])
        .with_progress(610.)
        .with_speed("26", "km/h")
        .with_summary("4 min", format!("710 m  ·  {}", clock(10, 42)))
}

pub fn speed() -> SpeedTrip {
    // A start, a wait at a crossing, and then the open road.
    let trace = [
        0., 4., 12., 21., 28., 31., 30., 26., 14., 3., 0., 0., 6., 17., 27., 34., 38., 41., 40.,
        36., 33., 37., 43., 46., 44., 42.,
    ];
    SpeedTrip::new(120.)
        .with_speed(42.)
        .with_limit(50., "Limit 50")
        .with_trace(trace)
        .with_trip("12.4 km", "32 min  ·  average 23")
}

pub fn flight() -> FlightCard {
    let (from, to) = (clock(14, 5), clock(17, 40));
    FlightCard::new(("Fern Bay", &from), ("North Tor", &to))
        .with_title("Flight 218")
        .with_headline("1 h 24 min", "until landing")
        .with_facts([("Gate", "B12"), ("Seat", "14C"), ("Belt", "3")])
        .with_progress(0.61)
        .with_reminder("Tell me before landing", false)
}

pub fn parcel() -> ArrivalCard {
    let way = points(&[
        (-240., 250.),
        (-240., 6.),
        (-120., 6.),
        (-120., -120.),
        (118., -120.),
        (118., -246.),
        (180., -246.),
    ]);
    ArrivalCard::new(town(), way)
        .with_title("Parcel from Acme")
        .with_vehicle(ArrivalVehicle::Van)
        .with_headline("8 min", format!("arrives {}", clock(10, 42)))
        .with_stages(["Packed", "On its way", "Delivered"], 1)
        .with_progress(300.)
        .with_person("Robin", "White van  ·  TOR 214")
        .with_actions([
            (IconName::Chat, "Message Robin"),
            (IconName::Note, "Leave a note"),
        ])
}

pub fn compass() -> CompassCard {
    CompassCard::new(312.).with_target(6., "Lake hut", "1.2 km")
}

/// A time as the region writes it.
pub fn clock(hour: u16, minute: u16) -> String {
    rusty_gui::locale::current().minutes(hour * 60 + minute)
}
/// A round over two hills.
pub fn run() -> TrackCard {
    let way: Vec<_> = (0..=240)
        .map(|i| {
            let a = i as f32 / 240. * std::f32::consts::TAU * 0.965;
            let bends = 170. * (3. * a).cos() + 45. * (7. * a).sin();
            let far = 1080. + 260. * (2. * a + 0.6).sin() + bends;
            let hills = 58. * (a - 1.1).sin() + 42. * (2. * a + 0.4).sin();
            let height = 128. + hills + 9. * (5. * a).cos();
            TrackPoint::new(far * a.cos() * 1.25, far * a.sin(), height)
        })
        .collect();
    let climb: f32 = way
        .windows(2)
        .map(|w| (w[1].height - w[0].height).max(0.))
        .sum();
    let highest = way.iter().fold(0_f32, |most, p| most.max(p.height));
    let card = TrackCard::new(way).with_title("Morning run");
    let distance = format!("{:.1} km", card.distance() / 1000.);
    card.with_headline(distance, "Two hills round").with_facts([
        ("Climb", format!("{climb:.0} m")),
        ("Highest", format!("{highest:.0} m")),
        ("Time", "46:12".into()),
    ])
}

/// The weather of a day that begins at `hour`: sun, then a shower in the evening.
pub fn weather(hour: u8) -> WeatherCard {
    WeatherCard::new((0..24).map(|i| {
        let at = (hour + i) % 24;
        let (sky, rain) = match at {
            0..=5 => (Sky::Clear, 0),
            6..=8 => (Sky::Fog, 10),
            9..=17 => (Sky::PartlyCloudy, 5),
            18 | 22 => (Sky::Cloudy, 35),
            19 | 21 => (Sky::Rain, 70),
            20 => (Sky::Rain, 90),
            _ => (Sky::PartlyCloudy, 15),
        };
        let warm = (f64::from(at) - 15.)
            .abs()
            .min(24. - (f64::from(at) - 15.).abs());
        let degrees = 19. - 11. * (1. - (warm / 12. * std::f64::consts::PI).cos()) * 0.5;
        Forecast::new("Fern Bay", at, degrees, sky)
            .with_daylight(6 * 60 + 40, 19 * 60 + 50)
            .with_feels_like(degrees - 2.)
            .with_rain_chance(rain)
            .with_range(8., 19.)
    }))
}

/// The buses of a morning, the first of them late or cancelled.
pub fn departures(late: i16, cancelled: bool) -> DepartureCard {
    let stops = ["Mill Lane", "Elm Street", "Park", "Oak Avenue"];
    let at = |minute: u16| 10 * 60 + minute;
    let away = 2.4 + f32::from(late) * 0.1;
    DepartureCard::new(
        10. * 60. + 24.,
        6.,
        [
            LineDeparture::new("7", "Harbor", at(42))
                .with_platform("Stand B")
                .with_delay(late)
                .with_cancelled(cancelled)
                .with_stops(stops, Some(away)),
            LineDeparture::new("12", "North Tor", at(51)).with_stops(stops, Some(3.)),
            LineDeparture::new("7", "Harbor", at(62)).with_stops(stops, None),
            LineDeparture::new("7", "Harbor", at(82)),
        ],
    )
}

/// A ride along the coast, with a change on the way.
pub fn train() -> TrainRide {
    let stop = |name: &str, minute| RideStop::new(name).with_minute(minute);
    let stops = [
        stop("Harbor", 832),
        stop("Old Mill", 840),
        stop("Stonebridge", 851).with_note("Change to line 2"),
        stop("Fern Bay", 859),
        stop("Clearwater", 867).with_note("Last stop, exit on the left"),
    ];
    TrainRide::new("Coast line", stops)
        .with_at(1.45)
        .with_now(845)
        .with_delay(0)
        .with_bell(true)
}

/// A ride below the city, just before a station.
pub fn metro() -> TrainRide {
    let names = [
        "Museum",
        "Market Hall",
        "Riverside",
        "Opera",
        "University",
        "Botanic Garden",
        "Stadium",
    ];
    let stops = names.iter().zip(600..).map(|(name, n)| {
        let stop = RideStop::new(*name).with_minute(600 + (n - 600) * 2);
        if *name == "Opera" {
            stop.with_note("Change to line 5")
        } else {
            stop
        }
    });
    TrainRide::new("Line 3", stops)
        .with_kind(RideKind::Tunnel)
        .with_color(7)
        .with_at(1.82)
        .with_now(603)
        .with_exit(4)
}

/// Over a pass to the summit and down to the other valley.
pub fn hike() -> MountainHike {
    let heights = [
        (0., 1180.),
        (1.6, 1420.),
        (3.1, 1790.),
        (3.9, 1760.),
        (5.2, 2120.),
        (6.4, 2040.),
        (7.6, 2580.),
        (8.3, 2460.),
        (9.4, 2010.),
        (10.6, 2090.),
        (12.4, 1530.),
        (14.2, 1240.),
    ];
    MountainHike::new("Eagle ridge", heights)
        .with_stops([
            HikeStop::new(HikeKind::Water, "Mirror lake", 3.7),
            HikeStop::new(HikeKind::Summit, "Eagle peak", 7.6),
            HikeStop::new(HikeKind::Hut, "Fern hut", 10.6),
        ])
        .with_snow(2250.)
        .with_walked(5.2)
}
