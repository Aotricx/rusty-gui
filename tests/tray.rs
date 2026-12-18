//! Tray icon: badge compositing, state handling and the headless backend.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::platform::dialogs::NativeMenuItem;
use rusty_gui::platform::events::{ServiceEvent, channel_sink};
use rusty_gui::platform::tray::{BadgeStyle, Tray, TrayConfig, TrayEvent, TrayIcon};
use std::time::Duration;

fn px(icon: &TrayIcon, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * icon.width + x) * 4) as usize;
    [
        icon.rgba[i],
        icon.rgba[i + 1],
        icon.rgba[i + 2],
        icon.rgba[i + 3],
    ]
}

/// An opaque blue-ish logo square.
fn logo(size: u32) -> TrayIcon {
    let mut rgba = Vec::new();
    for _ in 0..size * size {
        rgba.extend_from_slice(&[0x20, 0x60, 0xd0, 0xff]);
    }
    TrayIcon::from_rgba(size, size, rgba).expect("icon")
}

#[test]
fn icons_validate_their_pixel_buffers() {
    assert!(TrayIcon::from_rgba(2, 2, vec![0; 15]).is_err());
    assert!(TrayIcon::from_rgba(0, 2, vec![]).is_err());
    assert!(TrayIcon::from_rgba(2, 2, vec![0; 16]).is_ok());
    let png = rusty_gui::png::encode_rgba(2, 1, &[255, 0, 0, 255, 0, 255, 0, 128]);
    let icon = TrayIcon::from_png(&png).expect("png");
    assert_eq!((icon.width, icon.height), (2, 1));
    assert_eq!(px(&icon, 1, 0), [0, 255, 0, 128]);
    assert!(TrayIcon::from_png(b"not a png").is_err());
}

#[test]
fn the_badge_dot_is_red_with_a_transparent_ring_around_it() {
    let size = 64u32;
    let base = logo(size);
    let style = BadgeStyle::default();
    let badged = base.with_badge(&style);
    let s = size as f32;
    let (cx, cy, r, ring) = (0.8 * s, 0.2 * s, 0.2 * s, 0.06 * s);

    // The centre of the dot is opaque badge red.
    assert_eq!(px(&badged, cx as u32, cy as u32), [0xef, 0x44, 0x44, 0xff]);
    // Just inside the dot's edge is still red; just outside the ring is the logo.
    assert_eq!(
        px(&badged, (cx + r - 2.0) as u32, cy as u32),
        [0xef, 0x44, 0x44, 0xff]
    );
    assert_eq!(
        px(&badged, cx as u32, (cy - r + 2.0) as u32),
        [0xef, 0x44, 0x44, 0xff]
    );
    assert_eq!(
        px(&badged, cx as u32, (cy + r + ring + 2.0) as u32),
        px(&base, 0, 0)
    );
    // Midway through the ring the logo has been cut away (transparent).
    let mid = (cy + r + ring / 2.0) as u32;
    assert_eq!(px(&badged, cx as u32, mid)[3], 0, "ring must be clear");
    // Far from the badge nothing changed.
    assert_eq!(px(&badged, 2, 60), px(&base, 2, 60));
    assert_eq!(px(&badged, 30, 30), px(&base, 30, 30));
    // The source icon is untouched.
    assert_eq!(px(&base, cx as u32, cy as u32), [0x20, 0x60, 0xd0, 0xff]);
}

#[test]
fn the_badge_edge_is_antialiased_not_jagged() {
    let badged = logo(64).with_badge(&BadgeStyle::default());
    let s = 64.0f32;
    let (cx, cy, r) = (0.8 * s, 0.2 * s, 0.2 * s);
    // Walk along the dot's edge: some pixels must be partially covered.
    let mut partial = 0;
    for deg in 0..360 {
        let a = (deg as f32).to_radians();
        let x = (cx + r * a.cos()).floor() as u32;
        let y = (cy + r * a.sin()).floor() as u32;
        let p = px(&badged, x, y);
        if p[3] != 0 && p != [0xef, 0x44, 0x44, 0xff] && p != [0x20, 0x60, 0xd0, 0xff] {
            partial += 1;
        }
    }
    assert!(
        partial > 20,
        "edge should blend; blended samples: {partial}"
    );
}

#[test]
fn badges_work_on_transparent_and_small_and_non_square_icons() {
    // Fully transparent icon: the dot appears, the ring adds no halo.
    let empty = TrayIcon::from_rgba(32, 32, vec![0; 32 * 32 * 4]).expect("icon");
    let badged = empty.with_badge(&BadgeStyle::default());
    assert_eq!(px(&badged, 25, 6), [0xef, 0x44, 0x44, 0xff]);
    assert_eq!(px(&badged, 5, 25), [0, 0, 0, 0]);
    let ring_y = (0.2f32 * 32.0 + 0.2 * 32.0 + 0.03 * 32.0) as u32;
    assert_eq!(px(&badged, 25, ring_y)[3], 0);
    // Tiny and wide icons neither panic nor leave the buffer.
    for (w, h) in [
        (1, 1),
        (2, 2),
        (3, 7),
        (16, 16),
        (64, 16),
        (16, 64),
        (22, 22),
    ] {
        let icon = TrayIcon::from_rgba(w, h, vec![255; (w * h * 4) as usize]).expect("icon");
        let b = icon.with_badge(&BadgeStyle::default());
        assert_eq!(b.rgba.len(), icon.rgba.len());
    }
    // A custom colour is honoured.
    let style = BadgeStyle {
        color: [0, 200, 0, 255],
        ..BadgeStyle::default()
    };
    assert_eq!(px(&logo(64).with_badge(&style), 51, 13), [0, 200, 0, 255]);
}

#[test]
fn tray_state_follows_unread_count_menu_and_tooltip() {
    let (sink, _rx) = channel_sink::<TrayEvent>();
    let menu = vec![
        NativeMenuItem::action("open", "Open"),
        NativeMenuItem::Separator,
        NativeMenuItem::action("quit", "Quit"),
    ];
    let config = TrayConfig::new("app", "My App", logo(32)).with_menu(menu.clone());
    let (tray, handle) = Tray::fake(config, sink);
    let snap = handle.snapshot();
    assert_eq!(snap.unread, 0);
    assert_eq!(snap.tooltip, "My App");
    assert_eq!(snap.menu, menu);
    let base = snap.icon.clone();

    tray.set_unread(3);
    let snap = handle.snapshot();
    assert_eq!(snap.unread, 3);
    assert_eq!(snap.tooltip, "My App — 3 unread");
    assert_eq!(
        px(&snap.icon, 25, 6),
        [0xef, 0x44, 0x44, 0xff],
        "badge composited"
    );
    assert_ne!(snap.icon, base);

    let applies = handle.apply_count();
    tray.set_unread(3);
    assert_eq!(
        handle.apply_count(),
        applies,
        "unchanged count does no work"
    );
    tray.set_unread(120);
    assert_eq!(handle.snapshot().tooltip, "My App — 120 unread");
    tray.set_unread(0);
    assert_eq!(handle.snapshot().icon, base, "badge removed exactly");
    assert_eq!(handle.snapshot().tooltip, "My App");
    assert_eq!(tray.unread(), 0);

    tray.set_menu(vec![NativeMenuItem::action("only", "Only")]);
    assert_eq!(handle.snapshot().menu.len(), 1);
    tray.set_tooltip("Renamed");
    assert_eq!(handle.snapshot().tooltip, "Renamed");

    assert!(!handle.is_removed());
    drop(tray);
    assert!(handle.is_removed(), "dropping the tray removes the icon");
}

#[test]
fn clicks_and_menu_choices_reach_the_sink() {
    let (sink, rx) = channel_sink::<TrayEvent>();
    let menu = vec![
        NativeMenuItem::action("open", "Open"),
        NativeMenuItem::Action {
            id: "off".into(),
            label: "Disabled".into(),
            shortcut: None,
            enabled: false,
            checked: false,
        },
        NativeMenuItem::Submenu {
            label: "More".into(),
            items: vec![NativeMenuItem::action("nested", "Nested")],
        },
    ];
    let (_tray, handle) = Tray::fake(
        TrayConfig::new("app", "App", logo(16)).with_menu(menu),
        sink,
    );
    handle.click();
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(1)).expect("click"),
        TrayEvent::Click
    );
    assert!(handle.choose("open"));
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(1)).expect("menu"),
        TrayEvent::MenuItem("open".into())
    );
    assert!(handle.choose("nested"), "submenu items are reachable");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(1)).expect("nested"),
        TrayEvent::MenuItem("nested".into())
    );
    assert!(!handle.choose("off"), "disabled items never fire");
    assert!(!handle.choose("nope"), "unknown ids never fire");
    assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
}

#[test]
fn tray_events_round_trip_through_user_events() {
    for ev in [TrayEvent::Click, TrayEvent::MenuItem("a \"b\" ü".into())] {
        let user = rusty_gui::Event::User(rusty_gui::UserEvent {
            tag: TrayEvent::TAG,
            data: ev.encode(),
        });
        assert_eq!(TrayEvent::from_event(&user), Some(ev));
    }
    assert_eq!(TrayEvent::decode("garbage"), None);
}
