//! Live reports follow caller updates and settle.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn mount<W: Widget>(widget: W) -> HeadlessHost<W> {
    let mut h = HeadlessHost::new(widget, Theme::default_dark(), 340, 360, 1., false)
        .with_padding(Insets::all(0.));
    h.layout();
    h
}
fn says<W: Widget>(h: &mut HeadlessHost<W>, text: &str) -> bool {
    h.layout();
    h.accessibility_tree()
        .iter()
        .any(|n| n.label.contains(text))
}

#[test]
fn parcel_follows_scans_and_stops_at_delivery() {
    let mut scan = ParcelScan {
        stops: ["Depot", "Park", "Home"].map(String::from).into(),
        position: 1.2,
        time: "4:20 PM".into(),
        stage: ParcelStage::Delayed,
    };
    let mut h = mount(ParcelRoute::new(scan.clone()));
    assert!(says(&mut h, "Delayed") && says(&mut h, "Park"));
    scan.stage = ParcelStage::Delivered;
    h.widget.update(scan);
    assert!(says(&mut h, "Delivered") && says(&mut h, "Home"));
    assert!(h.widget.wants_tick());
    for _ in 0..4 {
        h.step_tick(100.);
    }
    assert!(!h.widget.wants_tick());
    h.widget
        .set_state(GlanceState::Missing("Awaiting scan".into()));
    assert!(!says(&mut h, "Delivered"));
}
#[test]
fn live_surf_stops_when_the_sea_is_flat_or_the_report_is_old() {
    let mut data = SurfReport {
        tide_m: vec![0.5, 2., 1.],
        start_hour: 6,
        hours: 12,
        now: 0.5,
        waves_m: 1.4,
        period_s: 11,
        wind: "NW 9 kn".into(),
        best: 2.0..4.0,
    };
    let mut h = mount(TideSurf::new(data.clone()));
    assert!(h.widget.wants_tick());
    assert!(says(&mut h, "2.00 m"));
    h.widget.set_state(GlanceState::Stale("Yesterday".into()));
    h.layout();
    assert!(!h.widget.wants_tick());
    data.waves_m = 0.;
    h.widget.update(data.clone());
    h.widget.set_state(GlanceState::Live);
    h.layout();
    for _ in 0..4 {
        h.step_tick(100.);
    }
    assert!(!h.widget.wants_tick());
    data.waves_m = 1.;
    h.theme.motion.reduced = true;
    h.widget.update(data);
    h.layout();
    assert!(!h.widget.wants_tick());
}
#[test]
fn golf_updates_the_approach_and_shot_count() {
    let mut round = HoleReport {
        hole: 8,
        par: 4,
        yards: [98, 110, 123],
        wind: "N 8 mph".into(),
        wind_from: 0.,
        shots: vec![(0.2, 0.4)],
    };
    let mut h = mount(GolfApproach::new(round.clone()));
    assert!(says(&mut h, "Front 98") && says(&mut h, "Back 123"));
    round.shots.push((0.5, 0.8));
    round.yards = [8, 20, 33];
    h.widget.update(round);
    assert!(says(&mut h, "2 shots") && says(&mut h, "20 yd"));
}
#[test]
fn greenhouse_reports_dry_soil_and_vent_changes() {
    let mut data = GreenhouseReport {
        celsius: 24.,
        humidity: 67,
        soil: 45,
        lux: 14500,
        vents: 20,
    };
    let mut h = mount(Greenhouse::new(data.clone()));
    assert!(says(&mut h, "Soil 45%"));
    data.soil = 8;
    data.vents = 80;
    h.widget.update(data);
    assert!(says(&mut h, "Soil 8%") && says(&mut h, "80% open") && h.widget.wants_tick());
}
#[test]
fn tare_keeps_the_bowl_out_of_later_readings() {
    let mut d = ScaleReading::new(315., vec![("Flour".into(), 200.), ("Milk".into(), 100.)], 0);
    let mut h = mount(KitchenScale::new(d.clone()));
    h.click_on("Tare").unwrap();
    assert_eq!(h.widget.grams(), 0.);
    d.grams += 60.;
    h.widget.update(d);
    assert!(says(&mut h, "60 g") && says(&mut h, "Milk"));
    h.press_key(Key::Enter);
    assert_eq!(h.widget.grams(), 0.);
}
#[test]
fn a_stalled_printer_stands_out_until_it_resumes() {
    let jobs = |stage| {
        vec![
            PrintJob::new("A", 120)
                .with_layer(55)
                .with_stage(PrintStage::Printing)
                .with_left(15),
            PrintJob::new("B", 90).with_stage(stage),
        ]
    };
    let mut h = mount(PrinterFarm::new(jobs(PrintStage::Fault("Filament".into()))));
    assert!(says(&mut h, "Filament") && says(&mut h, "15 min"));
    h.widget.update(jobs(PrintStage::Printing));
    assert!(!says(&mut h, "Filament") && says(&mut h, "2 printing"));
}
#[test]
fn gusts_and_lulls_are_checked_against_the_callers_window() {
    let mut d = WindReport {
        from: 315.,
        knots: 12.,
        gust: 26.,
        range: 10.0..=22.0,
    };
    let mut h = mount(KiteWind::new(d.clone()));
    assert!(says(&mut h, "Too strong"));
    d.gust = 14.;
    d.knots = 8.;
    h.widget.update(d.clone());
    assert!(says(&mut h, "Too weak"));
    d.knots = 11.;
    h.widget.update(d);
    assert!(says(&mut h, "In range"));
}
#[test]
fn chess_follows_the_latest_move_and_both_clocks() {
    let clock = |fen, last| {
        ChessClock::new(["White", "Black"], std::time::Duration::from_secs(120))
            .with_position(fen, Some(last))
    };
    let mut h = mount(ChessGame::new(GameReport::new(
        clock("4k3/8/8/8/8/8/3K4/8 b", "e1d2"),
        0.,
    )));
    assert!(says(&mut h, "Even") && says(&mut h, "2:00"));
    assert!(says(&mut h, "Paused"));
    h.widget.update(GameReport::new(
        clock("8/4k3/8/8/8/8/3K4/8 w", "e8e7")
            .with_running(true)
            .with_left(
                std::time::Duration::from_secs(103),
                std::time::Duration::from_secs(97),
            ),
        -0.6,
    ));
    assert!(says(&mut h, "White 1:43") && says(&mut h, "Black 1:37"));
    assert!(!says(&mut h, "Paused"));
    assert!(says(&mut h, "Black +0.6") && says(&mut h, "e8–e7"));
    assert!(h.widget.wants_tick());
}

#[test]
fn reduced_motion_shows_the_new_position_without_frames() {
    let mut theme = Theme::default_light();
    theme.motion.reduced = true;
    let mut data = WindReport {
        from: 350.,
        knots: 9.,
        gust: 11.,
        range: 10.0..=17.0,
    };
    let mut h = HeadlessHost::new(KiteWind::new(data.clone()), theme, 320, 360, 2., true);
    h.layout();
    data.from = 10.;
    data.knots = 11.;
    h.widget.update(data);
    assert!(says(&mut h, "From 10°"));
    assert!(!h.is_tick_armed());
}

#[test]
fn sensor_changes_while_missing_do_not_schedule_invisible_motion() {
    let mut data = GreenhouseReport {
        celsius: 21.,
        humidity: 65,
        soil: 14,
        lux: 2000,
        vents: 10,
    };
    let mut h =
        mount(Greenhouse::new(data.clone()).with_state(GlanceState::Missing("Waiting".into())));
    data.vents = 90;
    h.widget.update(data);
    assert!(says(&mut h, "Waiting"));
    assert!(!h.is_tick_armed());
}

#[test]
fn tare_preserves_the_target_and_reports_overshoot() {
    let mut d = ScaleReading::new(100., vec![("Water".into(), 20.)], 0);
    let mut h = mount(KitchenScale::new(d.clone()));
    h.click_on("Tare").unwrap();
    d.grams = 120.;
    h.widget.update(d.clone());
    assert!(says(&mut h, "Target reached"));
    d.grams += 5.;
    h.widget.update(d);
    assert!(says(&mut h, "Too much") && says(&mut h, "5 g"));
}

#[test]
fn stops_remaining_count_the_destination_until_delivery() {
    let mut scan = ParcelScan {
        stops: ["Mill", "Lake", "Park", "Market"].map(String::from).into(),
        position: 1.4,
        time: "3:40 PM".into(),
        stage: ParcelStage::Transit,
    };
    let mut h = mount(ParcelRoute::new(scan.clone()));
    assert!(says(&mut h, "2 stops away"));
    scan.position = 2.;
    h.widget.update(scan);
    assert!(says(&mut h, "1 stop away"));
}
#[test]
fn the_twelfth_printer_moves_and_reports_its_own_time() {
    let jobs = |layer| {
        (0..12)
            .map(|i| {
                PrintJob::new(format!("Bay {i}"), 100)
                    .with_stage(PrintStage::Printing)
                    .with_left(i + 1)
                    .with_layer(if i == 11 { layer } else { 20 })
            })
            .collect()
    };
    let mut h = mount(PrinterFarm::new(jobs(55)));
    assert!(!h.widget.wants_tick());
    h.widget.update(jobs(75));
    assert!(h.widget.wants_tick());
    assert!(says(&mut h, "12 min") && says(&mut h, "75 %"));
}

#[test]
fn the_roundest_corners_leave_the_hours_and_light_level_whole() {
    let mut surf = TideSurf::new(SurfReport {
        tide_m: vec![0.5, 2., 1.],
        start_hour: 6,
        hours: 12,
        now: 0.5,
        waves_m: 0.,
        period_s: 11,
        wind: "NW 9 kn".into(),
        best: 2.0..4.0,
    });
    // The last hour stands under a corner of the plot.
    surf.set_size(Some(GlanceSize::Large));
    same_with_round_corners(surf, 231, 248);
    let mut greenhouse = Greenhouse::new(GreenhouseReport {
        celsius: 24.,
        humidity: 60,
        soil: 50,
        lux: 12_000,
        vents: 70,
    });
    greenhouse.set_size(Some(GlanceSize::Large));
    same_with_round_corners(greenhouse, 21, 35);
}
/// Compares the right half of rows `top..bottom` between the usual and the roundest corners.
fn same_with_round_corners<W: Widget>(widget: W, top: usize, bottom: usize) {
    let mut h = mount(widget);
    h.theme.motion.reduced = true;
    let mut rows = |factor| {
        h.theme.radii = Radii::from_factor(factor);
        h.layout();
        let picture = h.render();
        let line = picture.data.len() / picture.height as usize;
        // The outermost points hold the edge of the card itself, which does change.
        (top..bottom)
            .flat_map(|y| picture.data[y * line + line / 2..(y + 1) * line - line / 24].to_vec())
            .collect::<Vec<_>>()
    };
    assert!(rows(1.) == rows(2.), "a corner cuts what stands beside it");
}
