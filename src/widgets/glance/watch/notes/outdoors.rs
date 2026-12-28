//! A watering plan and a parking reminder.
use super::*;

/// A scheduled run of one irrigation zone.
#[derive(Clone, Debug)]
pub struct WateringZone {
    /// Name of the zone.
    pub zone: String,
    /// Local start time as written by the app.
    pub start: String,
    /// Scheduled minutes.
    pub minutes: u32,
    /// Minutes already watered.
    pub elapsed: u32,
}
notebook!(
    IrrigationPlan,
    WateringZone,
    "Inspect a garden watering plan without operating a valve."
);
impl Subject for WateringZone {
    fn page(&self, all: &[Self], index: usize, _: bool) -> Page {
        let total: u64 = all.iter().map(|z| u64::from(z.minutes)).sum();
        Page {
            headline: self.zone.clone(),
            caption: format!("{} · {}/{} min", self.start, self.elapsed, self.minutes),
            detail: format!(
                "Zone {} of {} · {total} min scheduled",
                index + 1,
                all.len()
            ),
            action: "Next zone",
            icon: IconName::ChevronRight,
        }
    }
    fn picture(
        &self,
        _: &[Self],
        _: usize,
        _: bool,
        f: &mut Field<'_, '_>,
        ink: Tones<'_>,
        size: GlanceSize,
    ) {
        let greens = [tone(ink, 2, 0.4), tone(ink, 5, 0.63), tone(ink, 5, 0.8)];
        let water = tone(ink, 0, 0.72);
        let soil = tone(ink, 1, 0.46);
        let rim = tone(ink, 1, 0.72);
        f.light((0., 53.), [70., 45.], greens[1], 0.2);
        f.poly(
            &[
                (-69., 62.),
                (-7., 41.),
                (69., 58.),
                (69., 68.),
                (6., 91.),
                (-69., 72.),
            ],
            soil,
        );
        f.poly(&[(-69., 62.), (6., 81.), (6., 91.), (-69., 72.)], rim);
        f.poly(&[(-69., 62.), (-7., 41.), (69., 58.), (6., 81.)], rim);
        f.poly(&[(-62., 62.), (-7., 44.), (62., 58.), (6., 78.)], soil);
        // Two staggered plantings. Individual leaf silhouettes survive at icon size.
        for j in 0..2 {
            for i in 0..5 {
                let x = -44. + i as f32 * 11. + j as f32 * 34.;
                let y = 66. - i as f32 * 3.6 + j as f32 * 8.;
                f.dot(x, y, 4., greens[0]);
                for k in 0..3 {
                    f.stamp(
                        "M0 0 Q-10 -6 0 -20 Q10 -6 0 0",
                        (x, y),
                        [(k as f32 - 1.) * 0.87, if k == 1 { 1. } else { 0.8 }],
                        greens[(k + i + j) % 3],
                    );
                }
            }
        }
        f.line((0., 56.), (0., 28.), 4., ink.steel(0.3));
        f.rect([-6., 25., 12., 5.], 2., greens[0]);
        if self.elapsed > 0 && self.elapsed < self.minutes {
            for side in [-1., 1.] {
                for i in 0..3 {
                    let end = side * (30. + i as f32 * 13.);
                    for k in 0..14 {
                        let u = k as f32 / 14.;
                        f.dot(
                            end * u,
                            25. - (40. + i as f32 * 20.) * u * (1. - u) + 16. * u * u,
                            1.3 - u * 0.6,
                            water,
                        );
                    }
                }
            }
        }
        if size != GlanceSize::Small {
            let bg = ink.t.palette.surface_sunken;
            f.line((-52., 97.), (52., 97.), 4., bg);
            if self.minutes > 0 {
                let end = -52. + 104. * self.elapsed.min(self.minutes) as f32 / self.minutes as f32;
                f.line((-52., 97.), (end, 97.), 4., water);
                f.dot(end, 97., 3., ink.t.palette.text);
            }
        }
    }
}

/// A parked vehicle and its position relative to the person.
#[derive(Clone, Debug)]
pub struct ParkingSpot {
    /// Bay or level.
    pub bay: String,
    /// Local expiry time.
    pub until: String,
    /// Remaining paid time.
    pub minutes_left: u32,
    /// Distance back to the vehicle.
    pub metres: u32,
    /// Direction to the car in degrees clockwise from north.
    pub bearing: u16,
    /// Wayfinding cue, such as the entrance.
    pub landmark: String,
}
notebook!(
    ParkingSession,
    ParkingSpot,
    "Turn the parking meter over to find the car."
);
impl Subject for ParkingSpot {
    const FLIP: bool = true;
    // Walking changes the bearing and distance, not the view the walker chose.
    const KEEP_SIDE: bool = true;
    fn page(&self, _: &[Self], _: usize, back: bool) -> Page {
        let time = format!("{} min", self.minutes_left);
        let bay = format!("{} · {}", self.bay, self.landmark);
        let distance = format!("{} m", self.metres);
        let angle = self.bearing % 360;
        if back {
            Page {
                headline: distance,
                caption: format!("{} · {angle}°", self.bay),
                detail: format!("{} · North up · {time} left", self.landmark),
                action: "Time left",
                icon: IconName::Clock,
            }
        } else {
            Page {
                headline: time,
                caption: format!("Until {}", self.until),
                detail: bay,
                action: "Find car",
                icon: IconName::Pin,
            }
        }
    }
    fn picture(
        &self,
        _: &[Self],
        _: usize,
        back: bool,
        f: &mut Field<'_, '_>,
        ink: Tones<'_>,
        size: GlanceSize,
    ) {
        let paint = tone(ink, 1, 0.75);
        let shade = tone(ink, 1, 0.52);
        let glass = tone(ink, 0, 0.31);
        let shine = ink.white();
        let line = ink.t.palette.muted;
        if back {
            for r in [46., 32., 18.] {
                f.dot(0., 50., r, line.with_alpha(0.16));
                f.dot(0., 50., r - 1., ink.t.palette.surface);
            }
            for i in 1..36 {
                let a = i as f32 * TAU / 36.;
                let at = |r: f32| (r * a.sin(), 50. - r * a.cos());
                f.line(at(46.), at(if i % 9 == 0 { 39. } else { 43. }), 1., line);
            }
            f.poly(&[(-3., 9.), (0., 1.), (3., 9.)], line);
            let angle = f32::from(self.bearing) * TAU / 360.;
            let x = angle.sin() * 36.;
            let y = 50. - angle.cos() * 36.;
            if self.metres > 0 {
                f.line(
                    (0., 50.),
                    (x, y),
                    4.,
                    ink.state.tint(crate::glance_color(ink.t, 1), ink.t),
                );
                f.dot(x, y, 8., glass);
                f.dot(x, y, 5., paint);
            }
            f.dot(0., 50., 6., line);
            f.dot(0., 50., 3., shine);
            return;
        }
        // A two-tone coupe seen from above, in its marked space.
        for y in [13., 87.] {
            f.line((-61., y), (64., y), 2., line.with_alpha(0.45));
        }
        f.line((-61., 13.), (-61., 87.), 2., line.with_alpha(0.45));
        f.rect([-48., 29., 104., 49.], 14., ink.night().with_alpha(0.32));
        f.rect([-48., 25., 104., 49.], 14., shade);
        f.rect([-47., 25., 102., 45.], 13., paint);
        f.rect([-38., 29., 70., 38.], 9., glass);
        f.poly(&[(-23., 27.), (13., 27.), (15., 69.), (-23., 69.)], paint);
        f.rect([-23., 33., 37., 29.], 6., shade);
        f.rect([-21., 34., 33., 26.], 5., paint);
        for y in [32., 63.] {
            f.line((38., y), (49., y), 4., shine);
            f.line((-44., y), (-40., y), 4., tone(ink, 7, 0.59));
        }
        for y in [23., 72.] {
            f.rect([17., y - 3., 7., 6.], 2., shade);
        }
        if size == GlanceSize::Large {
            f.line((37., 40.), (50., 40.), 1., shade);
            f.line((37., 55.), (50., 55.), 1., shade);
        }
    }
}
