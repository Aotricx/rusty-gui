//! A small town by the water for the map, drawn from shapes.
use rusty_gui::prelude::*;

/// Where the town is. The numbers after it are meters east and south of here.
pub const ORIGIN: MapPlace = MapPlace {
    lat: 54.32,
    lon: 10.15,
};
pub fn spot(east: f64, south: f64) -> MapPlace {
    let degree = 111_319.5;
    MapPlace::new(
        ORIGIN.lat - south / degree,
        ORIGIN.lon + east / (degree * ORIGIN.lat.to_radians().cos()),
    )
}
fn line(all: &[(f32, f32)]) -> Vec<Point> {
    all.iter().map(|p| Point::new(p.0, p.1)).collect()
}
/// The coast, from the north to the south.
fn coast() -> Vec<Point> {
    (0..=60)
        .map(|i| {
            let y = -3000. + i as f32 * 100.;
            let bay = (y / 620.).sin() * 150. + (y / 1500. + 0.6).cos() * 240.;
            Point::new(620. + bay, y)
        })
        .collect()
}
pub fn town() -> StreetMap {
    let shore = coast();
    let x_at = |y: f32| {
        let i = (((y + 3000.) / 100.) as usize).min(shore.len() - 1);
        shore[i].x
    };
    let mut streets = Vec::new();
    let quay = shore.iter().map(|p| Point::new(p.x - 60., p.y));
    streets.push(MapStreet::new("Quay Road", quay).with_width(22.));
    for (name, y, bend, width) in [
        ("Cliff Road", -2200., 120., 18.),
        ("Heath Way", -1720., 60., 14.),
        ("North Road", -1240., 90., 20.),
        ("Beech Way", -820., 60., 14.),
        ("Church Street", -430., 30., 18.),
        ("Market Street", -40., 0., 24.),
        ("Fern Lane", 330., -30., 14.),
        ("Mill Road", 760., -80., 20.),
        ("South Street", 1250., -60., 16.),
        ("Ferry Road", 1800., 80., 18.),
        ("Dune Way", 2350., 60., 14.),
    ] {
        let end = x_at(y) - 60.;
        let points = (0..=8).map(|i| {
            let k = i as f32 / 8.;
            let x = -3900. + (end + 3900.) * k;
            Point::new(x, y + (k * 6.).sin() * bend * (1. - k))
        });
        streets.push(MapStreet::new(name, points).with_width(width));
    }
    for (name, x, width) in [
        ("Heather Road", -3100., 18.),
        ("Moor Lane", -2500., 14.),
        ("West Ring", -1900., 24.),
        ("Orchard Road", -1240., 16.),
        ("School Street", -760., 14.),
        ("Station Road", -330., 20.),
        ("Bell Lane", 60., 12.),
    ] {
        let points = line(&[
            (x + 90., -2900.),
            (x, -1900.),
            (x + 40., -900.),
            (x, 0.),
            (x - 50., 900.),
            (x - 20., 1900.),
            (x + 60., 2900.),
        ]);
        streets.push(MapStreet::new(name, points).with_width(width));
    }
    let mut sea = shore.clone();
    sea.push(Point::new(5200., 3000.));
    sea.push(Point::new(5200., -3000.));
    let mut map = StreetMap::new(streets)
        .with_ground(MapGround::Water, sea)
        .with_ground(
            MapGround::Park,
            line(&[
                (-1170., -740.),
                (-830., -760.),
                (-800., -480.),
                (-1190., -470.),
            ]),
        )
        .with_ground(
            MapGround::Park,
            line(&[(-240., 420.), (0., 410.), (20., 660.), (-280., 690.)]),
        )
        .with_ground(
            MapGround::Water,
            line(&[
                (-1700., 300.),
                (-1480., 240.),
                (-1400., 460.),
                (-1620., 560.),
            ]),
        );
    // Houses along the streets, never twice the same.
    for i in 0..26 {
        for j in 0..24 {
            let (x, y) = (-1840. + i as f32 * 92., -1160. + j as f32 * 98.);
            let n = i * 7 + j * 13;
            let free = [-430., -40., 330., 760., 1250., -820., -1240.];
            let road = free.iter().any(|r| (y + 26. - *r).abs() < 48.);
            let cross = [-1900., -1240., -760., -330., 60.];
            let lane = cross.iter().any(|r| (x + 28. - *r).abs() < 62.);
            let park = (-1200. ..-780.).contains(&x) && (-800. ..-440.).contains(&y)
                || (-320. ..50.).contains(&x) && (380. ..700.).contains(&y)
                || (-1740. ..-1360.).contains(&x) && (200. ..580.).contains(&y);
            if road || lane || park || n % 5 == 0 || x + 80. > x_at(y) - 90. {
                continue;
            }
            let (w, h) = (34. + (n % 4) as f32 * 9., 30. + (n % 3) as f32 * 11.);
            map = map.with_ground(
                MapGround::Building,
                line(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)]),
            );
        }
    }
    map
}
