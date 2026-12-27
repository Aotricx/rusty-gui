//! StatusNotifierItem + DBusMenu over the in-crate D-Bus client.
//!
//! Exports two objects on the connection: `/StatusNotifierItem`
//! (`org.kde.StatusNotifierItem`) and `/MenuBar` (`com.canonical.dbusmenu`), then registers
//! with `org.kde.StatusNotifierWatcher`. When the watcher restarts the item registers again.

use super::{
    Backend, OlderPanel, TrayConfig, TrayError, TrayEvent, TrayIcon, TraySnapshot,
    action_is_enabled,
};
use crate::platform::dbus::{Connection, DbusError, Message, Reply, Value};
use crate::platform::dialogs::NativeMenuItem;
use crate::platform::events::EventSink;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const ITEM_IFACE: &str = "org.kde.StatusNotifierItem";
const MENU_IFACE: &str = "com.canonical.dbusmenu";
const PROPS_IFACE: &str = "org.freedesktop.DBus.Properties";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const CALL: Duration = Duration::from_secs(5);

/// One entry of the exported menu tree.
#[derive(Debug, Clone)]
enum Node {
    Action {
        id: i32,
        action: String,
        label: String,
        enabled: bool,
        checked: bool,
    },
    Separator {
        id: i32,
    },
    Submenu {
        id: i32,
        label: String,
        children: Vec<Node>,
    },
}

impl Node {
    fn id(&self) -> i32 {
        match self {
            Node::Action { id, .. } | Node::Separator { id } | Node::Submenu { id, .. } => *id,
        }
    }
}

fn build_nodes(items: &[NativeMenuItem], next: &mut i32) -> Vec<Node> {
    items
        .iter()
        .map(|item| {
            let id = *next;
            // 0 is the root; wrapping would take two billion menu entries.
            *next = next.checked_add(1).unwrap_or(1);
            match item {
                NativeMenuItem::Action {
                    id: action,
                    label,
                    enabled,
                    checked,
                    ..
                } => Node::Action {
                    id,
                    action: action.clone(),
                    label: label.clone(),
                    enabled: *enabled,
                    checked: *checked,
                },
                NativeMenuItem::Separator => Node::Separator { id },
                NativeMenuItem::Submenu { label, items } => Node::Submenu {
                    id,
                    label: label.clone(),
                    children: build_nodes(items, next),
                },
            }
        })
        .collect()
}

fn find(nodes: &[Node], id: i32) -> Option<&Node> {
    for n in nodes {
        if n.id() == id {
            return Some(n);
        }
        if let Node::Submenu { children, .. } = n {
            if let Some(found) = find(children, id) {
                return Some(found);
            }
        }
    }
    None
}

/// dbusmenu treats `_` as a mnemonic marker; a literal underscore is `__`.
fn label(text: &str) -> String {
    text.replace('_', "__")
}

fn node_props(node: &Node) -> Vec<(&'static str, Value)> {
    match node {
        Node::Action {
            label: l,
            enabled,
            checked,
            ..
        } => {
            let mut p = vec![
                ("label", Value::str(label(l))),
                ("enabled", Value::Bool(*enabled)),
                ("visible", Value::Bool(true)),
            ];
            if *checked {
                p.push(("toggle-type", Value::str("checkmark")));
                p.push(("toggle-state", Value::I32(1)));
            }
            p
        }
        Node::Separator { .. } => vec![("type", Value::str("separator"))],
        Node::Submenu { label: l, .. } => vec![
            ("label", Value::str(label(l))),
            ("enabled", Value::Bool(true)),
            ("visible", Value::Bool(true)),
            ("children-display", Value::str("submenu")),
        ],
    }
}

fn filtered(props: Vec<(&'static str, Value)>, names: &[String]) -> Value {
    Value::props(
        props
            .into_iter()
            .filter(|(k, _)| names.is_empty() || names.iter().any(|n| n == k))
            .collect(),
    )
}

/// `(ia{sv}av)` for `node`, expanded `depth` more levels (-1 = all).
fn layout(node: Option<&Node>, root: &[Node], depth: i32, names: &[String]) -> Value {
    let (id, props, children): (i32, Vec<(&'static str, Value)>, &[Node]) = match node {
        None => (0, vec![("children-display", Value::str("submenu"))], root),
        Some(n @ Node::Submenu { id, children, .. }) => (*id, node_props(n), children),
        Some(n) => (n.id(), node_props(n), &[]),
    };
    let kids = if depth == 0 {
        Vec::new()
    } else {
        children
            .iter()
            .map(|c| Value::variant(layout(Some(c), root, depth - 1, names)))
            .collect()
    };
    Value::Struct(vec![
        Value::I32(id),
        filtered(props, names),
        Value::array("v", kids),
    ])
}

struct Shared {
    snapshot: TraySnapshot,
    nodes: Vec<Node>,
    /// The next menu id. Ids are never reused, so a click the host sends for a menu it has
    /// not redrawn yet finds nothing instead of another action.
    next_id: i32,
    revision: u32,
    id: String,
}

fn argb_pixmap(icon: &TrayIcon) -> Value {
    // SNI pixmaps are ARGB32 in network byte order.
    let mut data = Vec::with_capacity(icon.rgba.len());
    for px in icon.rgba.chunks_exact(4) {
        data.extend_from_slice(&[px[3], px[0], px[1], px[2]]);
    }
    Value::array(
        "(iiay)",
        vec![Value::Struct(vec![
            Value::I32(icon.width as i32),
            Value::I32(icon.height as i32),
            Value::byte_array(&data),
        ])],
    )
}

fn item_property(s: &Shared, name: &str) -> Option<Value> {
    Some(match name {
        "Category" => Value::str("ApplicationStatus"),
        "Id" => Value::str(s.id.clone()),
        "Title" => Value::str(s.snapshot.title.clone()),
        "Status" => Value::str("Active"),
        "WindowId" => Value::U32(0),
        "IconName" | "OverlayIconName" | "AttentionIconName" | "AttentionMovieName"
        | "IconThemePath" => Value::str(""),
        "IconPixmap" => argb_pixmap(&s.snapshot.icon),
        "OverlayIconPixmap" | "AttentionIconPixmap" => Value::array("(iiay)", vec![]),
        "ToolTip" => Value::Struct(vec![
            Value::str(""),
            Value::array("(iiay)", vec![]),
            Value::str(s.snapshot.title.clone()),
            Value::str(s.snapshot.tooltip.clone()),
        ]),
        "ItemIsMenu" => Value::Bool(false),
        "Menu" => Value::path(if s.nodes.is_empty() { "/" } else { MENU_PATH }),
        _ => return None,
    })
}

const ITEM_PROPERTIES: [&str; 14] = [
    "Category",
    "Id",
    "Title",
    "Status",
    "WindowId",
    "IconName",
    "IconPixmap",
    "OverlayIconName",
    "OverlayIconPixmap",
    "AttentionIconName",
    "AttentionIconPixmap",
    "AttentionMovieName",
    "ToolTip",
    "ItemIsMenu",
];

fn menu_property(name: &str) -> Option<Value> {
    Some(match name {
        "Version" => Value::U32(3),
        "TextDirection" => Value::str("ltr"),
        "Status" => Value::str("normal"),
        "IconThemePath" => Value::array("s", vec![]),
        _ => return None,
    })
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn invalid(what: &str) -> Reply {
    Reply::Error {
        name: "org.freedesktop.DBus.Error.InvalidArgs".into(),
        message: what.into(),
    }
}

fn string_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn handle(shared: &Mutex<Shared>, sink: &EventSink<TrayEvent>, m: &Message) -> Reply {
    let path = m.path.as_deref().unwrap_or_default();
    let iface = m.interface.as_deref().unwrap_or_default();
    let member = m.member.as_deref().unwrap_or_default();
    match (path, iface, member) {
        (_, "org.freedesktop.DBus.Introspectable", "Introspect") => {
            Reply::Return(vec![Value::str(introspection(path))])
        }
        (ITEM_PATH | MENU_PATH, PROPS_IFACE, "Get") => {
            let (Some(i), Some(p)) = (
                m.body.first().and_then(Value::as_str),
                m.body.get(1).and_then(Value::as_str),
            ) else {
                return invalid("Get(ss)");
            };
            let s = lock(shared);
            let value = match (path, i) {
                (ITEM_PATH, ITEM_IFACE) => item_property(&s, p),
                (MENU_PATH, MENU_IFACE) => menu_property(p),
                _ => None,
            };
            match value {
                Some(v) => Reply::Return(vec![Value::variant(v)]),
                None => Reply::Error {
                    name: "org.freedesktop.DBus.Error.UnknownProperty".into(),
                    message: format!("{i}.{p}"),
                },
            }
        }
        (ITEM_PATH | MENU_PATH, PROPS_IFACE, "GetAll") => {
            let Some(i) = m.body.first().and_then(Value::as_str) else {
                return invalid("GetAll(s)");
            };
            let s = lock(shared);
            let entries: Vec<(&str, Value)> = match (path, i) {
                (ITEM_PATH, ITEM_IFACE) => {
                    let mut names = ITEM_PROPERTIES.to_vec();
                    names.push("Menu");
                    names
                        .into_iter()
                        .filter_map(|n| item_property(&s, n).map(|v| (n, v)))
                        .collect()
                }
                (MENU_PATH, MENU_IFACE) => ["Version", "TextDirection", "Status", "IconThemePath"]
                    .into_iter()
                    .filter_map(|n| menu_property(n).map(|v| (n, v)))
                    .collect(),
                _ => Vec::new(),
            };
            Reply::Return(vec![Value::props(entries)])
        }
        (ITEM_PATH | MENU_PATH, PROPS_IFACE, "Set") => Reply::Error {
            name: "org.freedesktop.DBus.Error.PropertyReadOnly".into(),
            message: "all properties are read-only".into(),
        },
        // A panel that shows the exported menu never asks for one. Those that cannot, as swaybar,
        // send `ContextMenu` for the right button, which would do nothing at all.
        (ITEM_PATH, ITEM_IFACE, "Activate" | "ContextMenu") => {
            sink(TrayEvent::Click);
            Reply::Return(vec![])
        }
        (ITEM_PATH, ITEM_IFACE, "SecondaryActivate" | "Scroll") => Reply::Return(vec![]),
        (MENU_PATH, MENU_IFACE, "GetLayout") => {
            let parent = m.body.first().and_then(Value::as_i32).unwrap_or(0);
            let depth = m.body.get(1).and_then(Value::as_i32).unwrap_or(-1);
            let names = string_list(m.body.get(2));
            let s = lock(shared);
            let node = if parent == 0 {
                None
            } else {
                match find(&s.nodes, parent) {
                    Some(n) => Some(n),
                    None => return invalid("no such menu item"),
                }
            };
            Reply::Return(vec![
                Value::U32(s.revision),
                layout(node, &s.nodes, depth, &names),
            ])
        }
        (MENU_PATH, MENU_IFACE, "GetGroupProperties") => {
            let ids: Vec<i32> = m
                .body
                .first()
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_i32).collect())
                .unwrap_or_default();
            let names = string_list(m.body.get(1));
            let s = lock(shared);
            let out = ids
                .iter()
                .filter_map(|id| {
                    let props = if *id == 0 {
                        vec![("children-display", Value::str("submenu"))]
                    } else {
                        node_props(find(&s.nodes, *id)?)
                    };
                    Some(Value::Struct(vec![
                        Value::I32(*id),
                        filtered(props, &names),
                    ]))
                })
                .collect();
            Reply::Return(vec![Value::array("(ia{sv})", out)])
        }
        (MENU_PATH, MENU_IFACE, "GetProperty") => {
            let id = m.body.first().and_then(Value::as_i32).unwrap_or(-1);
            let name = m.body.get(1).and_then(Value::as_str).unwrap_or_default();
            let s = lock(shared);
            let props = if id == 0 {
                vec![("children-display", Value::str("submenu"))]
            } else {
                match find(&s.nodes, id) {
                    Some(n) => node_props(n),
                    None => return invalid("no such menu item"),
                }
            };
            match props.into_iter().find(|(k, _)| *k == name) {
                Some((_, v)) => Reply::Return(vec![Value::variant(v)]),
                None => invalid("no such property"),
            }
        }
        (MENU_PATH, MENU_IFACE, "Event") => {
            let id = m.body.first().and_then(Value::as_i32).unwrap_or(-1);
            let kind = m.body.get(1).and_then(Value::as_str).unwrap_or_default();
            click(shared, sink, id, kind);
            Reply::Return(vec![])
        }
        (MENU_PATH, MENU_IFACE, "EventGroup") => {
            let mut missing = Vec::new();
            for ev in m.body.first().and_then(Value::as_array).unwrap_or_default() {
                let Some([Value::I32(id), Value::Str(kind), ..]) = ev.as_struct() else {
                    continue;
                };
                if !click(shared, sink, *id, kind) {
                    missing.push(Value::I32(*id));
                }
            }
            Reply::Return(vec![Value::array("i", missing)])
        }
        (MENU_PATH, MENU_IFACE, "AboutToShow") => Reply::Return(vec![Value::Bool(false)]),
        (MENU_PATH, MENU_IFACE, "AboutToShowGroup") => {
            Reply::Return(vec![Value::array("i", vec![]), Value::array("i", vec![])])
        }
        _ => Reply::Unhandled,
    }
}

/// Handles a dbusmenu event; returns whether `id` exists.
fn click(shared: &Mutex<Shared>, sink: &EventSink<TrayEvent>, id: i32, kind: &str) -> bool {
    let (found, action) = {
        let s = lock(shared);
        match find(&s.nodes, id) {
            Some(Node::Action { action, .. }) => (true, Some(action.clone())),
            Some(_) => (true, None),
            None => (id == 0, None),
        }
    };
    if kind == "clicked" {
        if let Some(action) = action {
            // The menu may have changed since the host drew it: only fire live, enabled items.
            let live = action_is_enabled(&lock(shared).snapshot.menu, &action);
            if live {
                sink(TrayEvent::MenuItem(action));
            }
        }
    }
    found
}

fn introspection(path: &str) -> String {
    let header = "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\" \
\"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n";
    let std_ifaces = "  <interface name=\"org.freedesktop.DBus.Introspectable\"><method name=\"Introspect\"><arg type=\"s\" direction=\"out\"/></method></interface>\n  <interface name=\"org.freedesktop.DBus.Properties\"><method name=\"Get\"><arg type=\"s\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/><arg type=\"v\" direction=\"out\"/></method><method name=\"GetAll\"><arg type=\"s\" direction=\"in\"/><arg type=\"a{sv}\" direction=\"out\"/></method></interface>\n";
    let body = match path {
        ITEM_PATH => {
            "  <interface name=\"org.kde.StatusNotifierItem\">\n    <property name=\"Category\" type=\"s\" access=\"read\"/>\n    <property name=\"Id\" type=\"s\" access=\"read\"/>\n    <property name=\"Title\" type=\"s\" access=\"read\"/>\n    <property name=\"Status\" type=\"s\" access=\"read\"/>\n    <property name=\"WindowId\" type=\"u\" access=\"read\"/>\n    <property name=\"IconName\" type=\"s\" access=\"read\"/>\n    <property name=\"IconPixmap\" type=\"a(iiay)\" access=\"read\"/>\n    <property name=\"OverlayIconName\" type=\"s\" access=\"read\"/>\n    <property name=\"OverlayIconPixmap\" type=\"a(iiay)\" access=\"read\"/>\n    <property name=\"AttentionIconName\" type=\"s\" access=\"read\"/>\n    <property name=\"AttentionIconPixmap\" type=\"a(iiay)\" access=\"read\"/>\n    <property name=\"AttentionMovieName\" type=\"s\" access=\"read\"/>\n    <property name=\"ToolTip\" type=\"(sa(iiay)ss)\" access=\"read\"/>\n    <property name=\"ItemIsMenu\" type=\"b\" access=\"read\"/>\n    <property name=\"Menu\" type=\"o\" access=\"read\"/>\n    <method name=\"Activate\"><arg type=\"i\" direction=\"in\"/><arg type=\"i\" direction=\"in\"/></method>\n    <method name=\"SecondaryActivate\"><arg type=\"i\" direction=\"in\"/><arg type=\"i\" direction=\"in\"/></method>\n    <method name=\"ContextMenu\"><arg type=\"i\" direction=\"in\"/><arg type=\"i\" direction=\"in\"/></method>\n    <method name=\"Scroll\"><arg type=\"i\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/></method>\n    <signal name=\"NewIcon\"/>\n    <signal name=\"NewToolTip\"/>\n    <signal name=\"NewStatus\"><arg type=\"s\"/></signal>\n  </interface>\n"
        }
        MENU_PATH => {
            "  <interface name=\"com.canonical.dbusmenu\">\n    <property name=\"Version\" type=\"u\" access=\"read\"/>\n    <property name=\"TextDirection\" type=\"s\" access=\"read\"/>\n    <property name=\"Status\" type=\"s\" access=\"read\"/>\n    <property name=\"IconThemePath\" type=\"as\" access=\"read\"/>\n    <method name=\"GetLayout\"><arg type=\"i\" direction=\"in\"/><arg type=\"i\" direction=\"in\"/><arg type=\"as\" direction=\"in\"/><arg type=\"u\" direction=\"out\"/><arg type=\"(ia{sv}av)\" direction=\"out\"/></method>\n    <method name=\"GetGroupProperties\"><arg type=\"ai\" direction=\"in\"/><arg type=\"as\" direction=\"in\"/><arg type=\"a(ia{sv})\" direction=\"out\"/></method>\n    <method name=\"GetProperty\"><arg type=\"i\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/><arg type=\"v\" direction=\"out\"/></method>\n    <method name=\"Event\"><arg type=\"i\" direction=\"in\"/><arg type=\"s\" direction=\"in\"/><arg type=\"v\" direction=\"in\"/><arg type=\"u\" direction=\"in\"/></method>\n    <method name=\"EventGroup\"><arg type=\"a(isvu)\" direction=\"in\"/><arg type=\"ai\" direction=\"out\"/></method>\n    <method name=\"AboutToShow\"><arg type=\"i\" direction=\"in\"/><arg type=\"b\" direction=\"out\"/></method>\n    <method name=\"AboutToShowGroup\"><arg type=\"ai\" direction=\"in\"/><arg type=\"ai\" direction=\"out\"/><arg type=\"ai\" direction=\"out\"/></method>\n    <signal name=\"LayoutUpdated\"><arg type=\"u\"/><arg type=\"i\"/></signal>\n  </interface>\n"
        }
        _ => "",
    };
    format!("{header}<node>\n{std_ifaces}{body}</node>\n")
}

pub(super) struct SniBackend {
    conn: Arc<Connection>,
    shared: Arc<Mutex<Shared>>,
    /// Shows the icon while no host for this kind of item runs.
    older: Option<Arc<dyn OlderPanel>>,
}

static SEQ: AtomicU32 = AtomicU32::new(1);

fn register(conn: &Connection, name: &str) -> Result<(), DbusError> {
    conn.call_method(
        WATCHER,
        "/StatusNotifierWatcher",
        WATCHER,
        "RegisterStatusNotifierItem",
        vec![Value::str(name)],
        CALL,
    )
    .map(drop)
}

pub(super) fn spawn(
    conn: Connection,
    config: &TrayConfig,
    state: &TraySnapshot,
    sink: EventSink<TrayEvent>,
    older: Option<Arc<dyn OlderPanel>>,
) -> Result<Box<dyn Backend>, TrayError> {
    let name = format!(
        "org.kde.StatusNotifierItem-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    );
    let mut next = 1;
    let shared = Arc::new(Mutex::new(Shared {
        nodes: build_nodes(&state.menu, &mut next),
        next_id: next,
        snapshot: state.clone(),
        revision: 1,
        id: config.id.clone(),
    }));
    let handler_shared = shared.clone();
    conn.set_method_handler(Arc::new(move |m: &Message| {
        handle(&handler_shared, &sink, m)
    }));
    let os = |e: DbusError| TrayError::Os(e.to_string());
    if !conn.request_name(&name).map_err(os)? {
        return Err(TrayError::Os(format!("could not own {name}")));
    }
    let conn = Arc::new(conn);
    // Re-register whenever a (new) watcher appears.
    let weak: Weak<Connection> = Arc::downgrade(&conn);
    let reg_name = name.clone();
    let panel = older.as_ref().map(Arc::downgrade);
    let needed = move |needed| {
        if let Some(older) = panel.as_ref().and_then(Weak::upgrade) {
            older.needed(needed);
        }
    };
    conn.on_signal(Arc::new(move |m: &Message| {
        if m.member.as_deref() != Some("NameOwnerChanged")
            || m.body.first().and_then(Value::as_str) != Some(WATCHER)
        {
            return;
        }
        if m.body
            .get(2)
            .and_then(Value::as_str)
            .is_none_or(str::is_empty)
        {
            needed(true);
            return;
        }
        let (weak, name, needed) = (weak.clone(), reg_name.clone(), needed.clone());
        std::thread::spawn(move || {
            if let Some(conn) = weak.upgrade() {
                needed(register(&conn, &name).is_err());
            }
        });
    }));
    let _ = conn.add_match(&format!(
        "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{WATCHER}'"
    ));
    match register(&conn, &name) {
        Ok(()) => {}
        Err(DbusError::Remote { ref name, .. })
            if name.ends_with("ServiceUnknown") || name.ends_with("NameHasNoOwner") =>
        {
            if !config.wait_for_host {
                let why = "no StatusNotifierWatcher is running (no tray host)";
                return Err(TrayError::Unavailable(why.into()));
            }
            if let Some(older) = &older {
                older.needed(true);
            }
        }
        Err(other) => return Err(TrayError::Os(other.to_string())),
    }
    Ok(Box::new(SniBackend {
        conn,
        shared,
        older,
    }))
}

impl Backend for SniBackend {
    fn apply(&self, state: &TraySnapshot) {
        let (icon_changed, tip_changed, menu_changed, revision) = {
            let mut s = lock(&self.shared);
            let icon = s.snapshot.icon != state.icon;
            let tip = s.snapshot.tooltip != state.tooltip || s.snapshot.title != state.title;
            let menu = s.snapshot.menu != state.menu;
            s.snapshot = state.clone();
            if menu {
                let mut next = s.next_id;
                s.nodes = build_nodes(&state.menu, &mut next);
                s.next_id = next;
                s.revision += 1;
            }
            (icon, tip, menu, s.revision)
        };
        let send = |m: Message| {
            let _ = self.conn.send(m);
        };
        if icon_changed {
            if let Some(older) = &self.older {
                older.show(&state.icon);
            }
            send(Message::signal(ITEM_PATH, ITEM_IFACE, "NewIcon"));
        }
        if tip_changed {
            send(Message::signal(ITEM_PATH, ITEM_IFACE, "NewToolTip"));
        }
        if menu_changed {
            send(
                Message::signal(MENU_PATH, MENU_IFACE, "LayoutUpdated")
                    .with_body(vec![Value::U32(revision), Value::I32(0)]),
            );
        }
    }

    fn name(&self) -> &'static str {
        "sni"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::dbus::fake::{FakeBus, FakeReply};
    use crate::platform::events::channel_sink;
    use std::sync::mpsc::{Sender, channel};

    struct Panel(Mutex<Sender<bool>>);
    impl OlderPanel for Panel {
        fn needed(&self, needed: bool) {
            let _ = lock(&self.0).send(needed);
        }
        fn show(&self, _: &TrayIcon) {}
    }

    #[test]
    fn a_panel_with_the_older_tray_shows_the_icon_only_while_no_other_does() {
        let bus = FakeBus::start().expect("bus"); // answers ServiceUnknown to everything
        let conn = Connection::connect_address(&bus.address()).expect("conn");
        let (sink, _events) = channel_sink::<TrayEvent>();
        let (tell, told) = channel();
        let icon = TrayIcon::from_rgba(1, 1, vec![255; 4]).expect("icon");
        let config = TrayConfig::new("a", "A", icon).waiting_for_host();
        let panel: Arc<dyn OlderPanel> = Arc::new(Panel(Mutex::new(tell)));
        let _tray = super::super::Tray::from_backend(config.clone(), |state| {
            spawn(conn, &config, state, sink, Some(panel))
        });
        let next = || told.recv_timeout(CALL).expect("the panel hears of it");
        assert!(next(), "nobody shows it at the start");
        let host = |now: &str| {
            let names = [WATCHER, "", now].map(Value::str).to_vec();
            let path = "/org/freedesktop/DBus";
            let signal = Message::signal(path, "org.freedesktop.DBus", "NameOwnerChanged");
            bus.emit(signal.with_body(names));
        };
        bus.set_handler(|_| FakeReply::Return(vec![]));
        host(":1.99");
        assert!(!next(), "a newer panel shows it");
        host("");
        assert!(next(), "the newer panel is gone");
    }
}
