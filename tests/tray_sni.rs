//! StatusNotifierItem + DBusMenu: against the fake bus and a private real `dbus-daemon`.

#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(unix)]

mod support_bus;

use rusty_gui::platform::dbus::fake::{FakeBus, FakeReply};
use rusty_gui::platform::dbus::{Connection, Message, Reply, Value};
use rusty_gui::platform::dialogs::NativeMenuItem;
use rusty_gui::platform::events::channel_sink;
use rusty_gui::platform::tray::{Tray, TrayConfig, TrayError, TrayEvent, TrayIcon};
use std::sync::Arc;
use std::time::Duration;
use support_bus::{PrivateBus, busctl};

const T: Duration = Duration::from_secs(5);

fn logo() -> TrayIcon {
    TrayIcon::from_rgba(32, 32, [0x20u8, 0x60, 0xd0, 0xff].repeat(32 * 32)).expect("icon")
}

fn menu() -> Vec<NativeMenuItem> {
    vec![
        NativeMenuItem::action("open", "Open_App"),
        NativeMenuItem::Separator,
        NativeMenuItem::Submenu {
            label: "More".into(),
            items: vec![NativeMenuItem::action("nested", "Nested")],
        },
        NativeMenuItem::Action {
            id: "off".into(),
            label: "Off".into(),
            shortcut: None,
            enabled: false,
            checked: true,
        },
        NativeMenuItem::action("quit", "Quit"),
    ]
}

/// A fake bus whose StatusNotifierWatcher accepts registrations.
fn watcher_bus() -> FakeBus {
    let bus = FakeBus::start().expect("bus");
    bus.set_handler(|m| {
        if m.member.as_deref() == Some("RegisterStatusNotifierItem") {
            FakeReply::Return(vec![])
        } else {
            FakeReply::Ignore
        }
    });
    bus
}

fn get(bus: &FakeBus, client: &str, path: &str, iface: &str, prop: &str) -> Value {
    let r = bus
        .call_client(
            client,
            Message::method_call(client, path, "org.freedesktop.DBus.Properties", "Get")
                .with_body(vec![Value::str(iface), Value::str(prop)]),
            T,
        )
        .unwrap_or_else(|e| panic!("Get {prop}: {e}"));
    r.body[0].as_variant().expect("variant").clone()
}

fn call(
    bus: &FakeBus,
    client: &str,
    path: &str,
    iface: &str,
    member: &str,
    body: Vec<Value>,
) -> Message {
    bus.call_client(
        client,
        Message::method_call(client, path, iface, member).with_body(body),
        T,
    )
    .unwrap_or_else(|e| panic!("{member}: {e}"))
}

const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";

#[test]
fn the_item_registers_and_exposes_its_properties() {
    let bus = watcher_bus();
    let conn = Connection::connect_address(&bus.address()).expect("conn");
    let me = conn.unique_name().to_string();
    let (sink, _rx) = channel_sink::<TrayEvent>();
    let tray = Tray::spawn_on_bus(
        TrayConfig::new("com.example.app", "My App", logo()).with_menu(menu()),
        sink,
        conn,
    )
    .expect("spawn");
    assert_eq!(tray.backend_name(), "sni");

    let reg = bus
        .wait_for(
            |m| m.member.as_deref() == Some("RegisterStatusNotifierItem"),
            T,
        )
        .expect("registered");
    assert_eq!(
        reg.destination.as_deref(),
        Some("org.kde.StatusNotifierWatcher")
    );
    let name = reg.body[0].as_str().expect("name").to_string();
    assert!(name.starts_with("org.kde.StatusNotifierItem-"), "{name}");
    assert_eq!(bus.owner_of(&name).as_deref(), Some(me.as_str()));

    let p = "/StatusNotifierItem";
    assert_eq!(get(&bus, &me, p, ITEM, "Id"), Value::str("com.example.app"));
    assert_eq!(get(&bus, &me, p, ITEM, "Title"), Value::str("My App"));
    assert_eq!(
        get(&bus, &me, p, ITEM, "Category"),
        Value::str("ApplicationStatus")
    );
    assert_eq!(get(&bus, &me, p, ITEM, "Status"), Value::str("Active"));
    assert_eq!(get(&bus, &me, p, ITEM, "ItemIsMenu"), Value::Bool(false));
    assert_eq!(get(&bus, &me, p, ITEM, "Menu"), Value::path("/MenuBar"));
    let pix = get(&bus, &me, p, ITEM, "IconPixmap");
    let first = pix.as_array().expect("array")[0]
        .as_struct()
        .expect("struct");
    assert_eq!(
        (first[0].clone(), first[1].clone()),
        (Value::I32(32), Value::I32(32))
    );
    // ARGB32: alpha first.
    assert_eq!(
        &first[2].as_bytes().expect("bytes")[..4],
        &[0xff, 0x20, 0x60, 0xd0]
    );
    let tip = get(&bus, &me, p, ITEM, "ToolTip");
    assert_eq!(tip.as_struct().expect("tip")[2], Value::str("My App"));

    let all = call(
        &bus,
        &me,
        p,
        "org.freedesktop.DBus.Properties",
        "GetAll",
        vec![Value::str(ITEM)],
    );
    assert!(all.body[0].get("IconPixmap").is_some() && all.body[0].get("Menu").is_some());
    let xml = call(
        &bus,
        &me,
        p,
        "org.freedesktop.DBus.Introspectable",
        "Introspect",
        vec![],
    );
    assert!(
        xml.body[0]
            .as_str()
            .expect("xml")
            .contains("org.kde.StatusNotifierItem")
    );
    drop(tray);
}

#[test]
fn no_watcher_means_unavailable() {
    let bus = FakeBus::start().expect("bus"); // answers ServiceUnknown to everything
    let conn = Connection::connect_address(&bus.address()).expect("conn");
    let (sink, _rx) = channel_sink::<TrayEvent>();
    let r = Tray::spawn_on_bus(TrayConfig::new("a", "A", logo()), sink, conn);
    assert!(matches!(r, Err(TrayError::Unavailable(_))), "{:?}", r.err());
}

#[test]
fn clicks_and_menu_events_reach_the_sink_and_only_for_live_items() {
    let bus = watcher_bus();
    let conn = Connection::connect_address(&bus.address()).expect("conn");
    let me = conn.unique_name().to_string();
    let (sink, rx) = channel_sink::<TrayEvent>();
    let tray = Tray::spawn_on_bus(
        TrayConfig::new("a", "A", logo()).with_menu(menu()),
        sink,
        conn,
    )
    .expect("spawn");

    // swaybar draws no menus and sends the right button as `ContextMenu`: that opens the app too.
    for button in ["Activate", "ContextMenu"] {
        let at = vec![Value::I32(1), Value::I32(2)];
        call(&bus, &me, "/StatusNotifierItem", ITEM, button, at);
        assert_eq!(rx.recv_timeout(T).expect(button), TrayEvent::Click);
    }

    // Layout: root(0) -> open(1), separator(2), More(3){nested(4)}, off(5), quit(6)
    let layout = call(
        &bus,
        &me,
        "/MenuBar",
        MENU,
        "GetLayout",
        vec![Value::I32(0), Value::I32(-1), Value::array("s", vec![])],
    );
    assert_eq!(layout.body[0], Value::U32(1));
    let root = layout.body[1].as_struct().expect("root");
    assert_eq!(root[0], Value::I32(0));
    let kids = root[2].as_array().expect("kids");
    assert_eq!(kids.len(), 5);
    let kid = |i: usize| {
        kids[i]
            .as_variant()
            .expect("v")
            .as_struct()
            .expect("s")
            .to_vec()
    };
    assert_eq!(
        kid(0)[1].get("label"),
        Some(&Value::str("Open__App")),
        "underscores are escaped"
    );
    assert_eq!(kid(1)[1].get("type"), Some(&Value::str("separator")));
    assert_eq!(
        kid(2)[1].get("children-display"),
        Some(&Value::str("submenu"))
    );
    let nested = kid(2)[2].as_array().expect("nested")[0]
        .as_variant()
        .expect("v")
        .as_struct()
        .expect("s")
        .to_vec();
    assert_eq!(nested[0], Value::I32(4));
    assert_eq!(kid(3)[1].get("enabled"), Some(&Value::Bool(false)));
    assert_eq!(kid(3)[1].get("toggle-state"), Some(&Value::I32(1)));

    let event = |id: i32, kind: &str| {
        call(
            &bus,
            &me,
            "/MenuBar",
            MENU,
            "Event",
            vec![
                Value::I32(id),
                Value::str(kind),
                Value::variant(Value::I32(0)),
                Value::U32(0),
            ],
        )
    };
    event(1, "clicked");
    assert_eq!(
        rx.recv_timeout(T).expect("open"),
        TrayEvent::MenuItem("open".into())
    );
    event(4, "clicked");
    assert_eq!(
        rx.recv_timeout(T).expect("nested"),
        TrayEvent::MenuItem("nested".into())
    );
    event(1, "hovered"); // not a click
    event(5, "clicked"); // disabled
    event(2, "clicked"); // separator
    event(999, "clicked"); // unknown
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());

    // Depth-limited layout and property filtering.
    let shallow = call(
        &bus,
        &me,
        "/MenuBar",
        MENU,
        "GetLayout",
        vec![
            Value::I32(0),
            Value::I32(0),
            Value::array("s", vec![Value::str("label")]),
        ],
    );
    assert!(
        shallow.body[1].as_struct().expect("root")[2]
            .as_array()
            .expect("kids")
            .is_empty()
    );
    let group = call(
        &bus,
        &me,
        "/MenuBar",
        MENU,
        "GetGroupProperties",
        vec![
            Value::array("i", vec![Value::I32(1), Value::I32(42)]),
            Value::array("s", vec![Value::str("label")]),
        ],
    );
    let entries = group.body[0].as_array().expect("entries");
    assert_eq!(entries.len(), 1, "unknown ids are skipped");
    assert_eq!(
        call(
            &bus,
            &me,
            "/MenuBar",
            MENU,
            "AboutToShow",
            vec![Value::I32(0)]
        )
        .body,
        vec![Value::Bool(false)]
    );
    assert_eq!(get(&bus, &me, "/MenuBar", MENU, "Version"), Value::U32(3));

    // After the menu changes, old ids stop working.
    tray.set_menu(vec![NativeMenuItem::action("fresh", "Fresh")]);
    event(5, "clicked");
    event(4, "clicked");
    event(1, "clicked"); // ids are never reused: the old "open" must not fire "fresh"
    assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
    // The old menu used 1..=6.
    event(7, "clicked");
    assert_eq!(
        rx.recv_timeout(T).expect("fresh"),
        TrayEvent::MenuItem("fresh".into())
    );
}

#[test]
fn unread_changes_signal_the_host_and_update_the_pixmap() {
    let bus = watcher_bus();
    let conn = Connection::connect_address(&bus.address()).expect("conn");
    let me = conn.unique_name().to_string();
    let (sink, _rx) = channel_sink::<TrayEvent>();
    let tray = Tray::spawn_on_bus(TrayConfig::new("a", "A", logo()), sink, conn).expect("spawn");
    tray.set_unread(4);
    assert!(
        bus.wait_for(|m| m.member.as_deref() == Some("NewIcon"), T)
            .is_some()
    );
    assert!(
        bus.wait_for(|m| m.member.as_deref() == Some("NewToolTip"), T)
            .is_some()
    );
    let pix = get(&bus, &me, "/StatusNotifierItem", ITEM, "IconPixmap");
    let data = pix.as_array().expect("a")[0].as_struct().expect("s")[2]
        .as_bytes()
        .expect("b");
    // Badge dot centre (25, 6) is red.
    let i = (6 * 32 + 25) * 4;
    assert_eq!(&data[i..i + 4], &[0xff, 0xef, 0x44, 0x44]);
    let tip = get(&bus, &me, "/StatusNotifierItem", ITEM, "ToolTip");
    assert_eq!(tip.as_struct().expect("tip")[3], Value::str("A — 4 unread"));
    tray.set_menu(menu());
    assert!(
        bus.wait_for(|m| m.member.as_deref() == Some("LayoutUpdated"), T)
            .is_some()
    );
}

/// How often the item asked a tray host to show it.
fn registrations(bus: &FakeBus) -> usize {
    let all = bus.received();
    let asks = |m: &&Message| m.member.as_deref() == Some("RegisterStatusNotifierItem");
    all.iter().filter(asks).count()
}

/// A tray host appears, and the item has `count` registrations soon after.
fn a_host_appears(bus: &FakeBus, count: usize) {
    bus.emit(
        Message::signal(
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameOwnerChanged",
        )
        .with_body(vec![
            Value::str("org.kde.StatusNotifierWatcher"),
            Value::str(""),
            Value::str(":1.99"),
        ]),
    );
    let deadline = std::time::Instant::now() + T;
    while registrations(bus) < count && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(registrations(bus), count);
}

#[test]
fn a_restarted_watcher_gets_the_item_again() {
    let bus = watcher_bus();
    let conn = Connection::connect_address(&bus.address()).expect("conn");
    let (sink, _rx) = channel_sink::<TrayEvent>();
    let _tray = Tray::spawn_on_bus(TrayConfig::new("a", "A", logo()), sink, conn).expect("spawn");
    assert_eq!(registrations(&bus), 1);
    a_host_appears(&bus, 2);
}

#[test]
fn an_icon_can_wait_for_a_panel_that_starts_later() {
    let bus = FakeBus::start().expect("bus"); // answers ServiceUnknown to everything
    let conn = Connection::connect_address(&bus.address()).expect("conn");
    let (sink, _rx) = channel_sink::<TrayEvent>();
    let config = TrayConfig::new("a", "A", logo()).waiting_for_host();
    let _tray = Tray::spawn_on_bus(config, sink, conn).expect("it waits");
    let before = registrations(&bus);
    a_host_appears(&bus, before + 1);
}

// ------------------------------------------------------------- real dbus-daemon

#[test]
fn a_real_daemon_and_busctl_see_a_valid_item() {
    let Some(bus) = PrivateBus::start() else {
        eprintln!("dbus-daemon not available; skipping");
        return;
    };
    // A stand-in watcher on the real daemon.
    let watcher = Connection::connect_address(&bus.address).expect("watcher");
    assert!(
        watcher
            .request_name("org.kde.StatusNotifierWatcher")
            .expect("own")
    );
    let registered = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let seen = registered.clone();
    watcher.set_method_handler(Arc::new(move |m: &Message| {
        if m.member.as_deref() == Some("RegisterStatusNotifierItem") {
            if let Some(n) = m.body.first().and_then(Value::as_str) {
                seen.lock().expect("lock").push(n.to_string());
            }
            return Reply::Return(vec![]);
        }
        Reply::Unhandled
    }));

    let conn = Connection::connect_address(&bus.address).expect("conn");
    let (sink, rx) = channel_sink::<TrayEvent>();
    let tray = Tray::spawn_on_bus(
        TrayConfig::new("com.example.real", "Real", logo()).with_menu(menu()),
        sink,
        conn,
    )
    .expect("spawn on a real daemon");
    let name = registered.lock().expect("lock")[0].clone();

    let Some(props) = busctl(
        &bus,
        &[
            "get-property",
            &name,
            "/StatusNotifierItem",
            ITEM,
            "Id",
            "Title",
            "Status",
        ],
    ) else {
        return;
    };
    eprintln!("busctl props: {props}");
    if props.contains("not found") {
        return;
    }
    assert!(
        props.contains("\"com.example.real\"") && props.contains("\"Real\""),
        "{props}"
    );
    let layout = busctl(
        &bus,
        &[
            "call",
            &name,
            "/MenuBar",
            MENU,
            "GetLayout",
            "iias",
            "0",
            "5",
            "0",
        ],
    )
    .expect("busctl");
    eprintln!("busctl layout: {layout}");
    assert!(
        layout.contains("Open__App") && layout.contains("separator"),
        "{layout}"
    );
    let act = busctl(
        &bus,
        &[
            "call",
            &name,
            "/StatusNotifierItem",
            ITEM,
            "Activate",
            "ii",
            "0",
            "0",
        ],
    )
    .expect("busctl");
    assert!(act.trim().is_empty(), "{act}");
    assert_eq!(
        rx.recv_timeout(T).expect("click via real daemon"),
        TrayEvent::Click
    );
    let ev = busctl(
        &bus,
        &[
            "call", &name, "/MenuBar", MENU, "Event", "isvu", "6", "clicked", "i", "0", "0",
        ],
    )
    .expect("busctl");
    assert!(ev.trim().is_empty(), "{ev}");
    assert_eq!(
        rx.recv_timeout(T).expect("menu via real daemon"),
        TrayEvent::MenuItem("quit".into())
    );
    drop(tray);
}
