//! When the next tick of an animation slower than the display comes, in seconds.
//!
//! Its clock is started anew after every picture, as the picture itself waits for the display.
//! What went by since the last tick counts, or each wait makes the animation slower.

/// The rest of an `interval` of which `since` went by since the last tick. That one came `late`
/// after its own time (before it, when negative).
pub(super) fn wait(interval: f64, since: f64, late: f64) -> f64 {
    (interval - late - since).clamp(0., interval * 1.5)
}

/// Whether a tick belongs to this frame of the display and not to the next, `frame` later. The
/// frames of a display never fall on the interval itself, so the nearest one counts.
pub(super) fn due(interval: f64, since: f64, late: f64, frame: f64) -> bool {
    since + late + frame / 2. >= interval
}

/// How long after its own time a tick came, for the next one to make up for. One that is far off,
/// as after a pause or a change of pace, starts the count anew.
pub(super) fn lateness(interval: f64, since: f64, late: f64) -> f64 {
    let behind = since + late - interval;
    if behind.abs() <= interval / 2. {
        behind
    } else {
        0.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCENE: f64 = 1. / 30.;
    const FRAME: f64 = 1. / 120.;

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn the_wait_counts_from_the_last_tick() {
        for (since, late, left) in [
            // Nothing drawn, and a picture that came two frames after the tick.
            (0., 0., SCENE),
            (2. * FRAME, 0., SCENE - 2. * FRAME),
            // The tick before was 3 ms late, or 2 ms early.
            (0., 0.003, SCENE - 0.003),
            (0.001, -0.002, SCENE + 0.001),
            // The picture took longer than the interval.
            (0.05, 0., 0.),
        ] {
            let got = wait(SCENE, since, late);
            assert!(near(got, left), "{since} {late}: {got} instead of {left}");
        }
    }

    #[test]
    fn a_scene_keeps_its_rate_though_each_picture_waits_for_the_display() {
        // Every timer is 1.3 ms late, and every picture comes with the second frame after it.
        let (mut now, mut late, mut last) = (0., 0., 0.);
        for _ in 0..300 {
            let drawn = ((now / FRAME).floor() + 2.) * FRAME;
            now = drawn + wait(SCENE, drawn - last, late) + 0.0013;
            late = lateness(SCENE, now - last, late);
            last = now;
        }
        assert!((now - 10.).abs() < 0.01, "300 pictures took {now} s");
    }

    #[test]
    fn a_tick_falls_on_the_nearest_frame_of_the_display() {
        // Four frames are a hair less than the interval. Waiting for a fifth gave 24 a second.
        assert!(due(SCENE, 4. * FRAME - 0.0002, 0., FRAME));
        assert!(!due(SCENE, 3. * FRAME, 0., FRAME));
        // On 144 Hz the ticks alternate between four and five frames and keep the rate.
        let frame = 1. / 144.;
        let (mut last, mut late, mut ticks) = (0., 0., 0);
        for n in 1..=1440 {
            let since = f64::from(n) * frame - last;
            if due(SCENE, since, late, frame) {
                late = lateness(SCENE, since, late);
                last = f64::from(n) * frame;
                ticks += 1;
            }
        }
        assert!((299..=301).contains(&ticks), "{ticks} ticks in ten seconds");
    }

    #[test]
    fn a_pause_is_not_made_up_for() {
        assert!(near(lateness(SCENE, SCENE + 0.004, 0.), 0.004));
        assert!(near(lateness(SCENE, 2., 0.), 0.));
        assert!(near(lateness(SCENE, 0.001, 0.), 0.));
    }
}
