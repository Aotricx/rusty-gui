//! The number on the app's icon: what the launcher of a Linux desktop hears, and the disc for
//! the Windows taskbar.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::platform::badge::{AppBadge, overlay};

#[test]
fn only_a_change_is_shown_and_the_number_goes_with_the_app() {
    let (badge, seen) = AppBadge::fake();
    for count in [0, 3, 3, 120, 0, 2] {
        badge.set(count);
    }
    drop(badge);
    assert_eq!(seen.shown(), [3, 120, 0, 2, 0]);
}

#[cfg(unix)]
#[test]
fn a_launcher_hears_the_count_of_its_app() {
    use rusty_gui::platform::dbus::fake::FakeBus;
    use rusty_gui::platform::dbus::{Connection, Message, Value};
    use std::time::Duration;

    let bus = FakeBus::start().unwrap();
    let conn = Connection::connect_address(&bus.address()).unwrap();
    let badge = AppBadge::on_bus("example", conn);
    let heard = |count: i64| {
        let props = Value::props(vec![
            ("count", Value::I64(count)),
            ("count-visible", Value::Bool(count > 0)),
        ]);
        let body = vec![Value::Str("application://example.desktop".into()), props];
        bus.wait_for(
            |m: &Message| {
                m.interface.as_deref() == Some("com.canonical.Unity.LauncherEntry")
                    && m.member.as_deref() == Some("Update")
                    && m.body == body
            },
            Duration::from_secs(60),
        )
        .is_some()
    };
    badge.set(4);
    assert!(heard(4));
    badge.set(0);
    assert!(heard(0), "nothing waits any more");
}

#[test]
fn the_disc_of_the_taskbar_keeps_its_number_inside() {
    if let Ok(folder) = std::env::var("BADGE_EVIDENCE") {
        for (n, size) in [(3, 16), (42, 16), (100, 16), (3, 32), (42, 32), (100, 32)] {
            let png = rusty_gui::png::encode_rgba(size, size, &overlay(n, size));
            std::fs::write(format!("{folder}/badge-{n}-{size}.png"), png).unwrap();
        }
    }
    for size in [16u32, 20, 24, 32] {
        for count in [1, 8, 42, 99, 100] {
            let rgba = overlay(count, size);
            assert_eq!(rgba.len(), (size * size * 4) as usize);
            let px = |x: u32, y: u32| &rgba[((y * size + x) * 4) as usize..][..4];
            // White parts of the number lie inside the disc, as much to the left as to the right.
            let light: Vec<_> = (0..size * size)
                .map(|at| (at % size, at / size))
                .filter(|(x, y)| px(*x, *y)[1] > 140 && px(*x, *y)[3] > 0)
                .collect();
            assert!(!light.is_empty(), "{count} at {size}");
            let middle = size as f32 / 2.;
            let (left, right) = light
                .iter()
                .fold((size, 0), |(l, r), (x, _)| (l.min(*x), r.max(*x + 1)));
            let off = (left + right) as f32 / 2. - middle;
            assert!(off.abs() <= size as f32 * 0.09, "{count} at {size}: {off}");
            for (x, y) in light {
                let (dx, dy) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
                assert!(dx.hypot(dy) < middle, "{count} at {size}");
            }
            assert_eq!(px(0, 0)[3], 0, "round");
        }
    }
}
