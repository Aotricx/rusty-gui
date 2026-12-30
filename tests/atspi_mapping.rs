//! AT-SPI mapping tables and an end-to-end exchange with an in-process fake bus peer.
#![cfg(unix)]
#![allow(clippy::expect_used, clippy::unwrap_used)]

use rusty_gui::accessibility::{AccessAction, AccessRole, LivePoliteness, Semantics, Toggled};
use rusty_gui::platform::atspi::{AtspiAdapter, Obj, ROOT_PATH};
use rusty_gui::platform::atspi_bus::{Connection, Message, MessageType, Type, Value};
use rusty_gui::platform::atspi_map::{
    atspi_role, node_actions, role, role_name, state, state_bits, state_name, state_words,
};
use rusty_gui::{AccessibilityTree, LayoutNode, Rect, WidgetId, WidgetRole};
use std::os::unix::net::UnixStream;

const A: &str = "org.a11y.atspi.Accessible";

#[test]
fn role_table_matches_atspi_enum() {
    use AccessRole as R;
    let table: &[(AccessRole, u32, &str)] = &[
        (R::Button, 43, "push button"),
        (R::Checkbox, 7, "check box"),
        (R::Switch, 62, "toggle button"),
        (R::Radio, 44, "radio button"),
        (R::Slider, 51, "slider"),
        (R::TextBox, 79, "entry"),
        (R::SearchBox, 79, "entry"),
        (R::MultilineTextBox, 61, "text"),
        (R::ComboBox, 11, "combo box"),
        (R::ListBox, 98, "list box"),
        (R::ListBoxOption, 32, "list item"),
        (R::List, 31, "list"),
        (R::ListItem, 32, "list item"),
        (R::Menu, 41, "popup menu"),
        (R::MenuBar, 34, "menu bar"),
        (R::MenuItem, 35, "menu item"),
        (R::TabList, 38, "page tab list"),
        (R::Tab, 37, "page tab"),
        (R::TabPanel, 39, "panel"),
        (R::Group, 39, "panel"),
        (R::StaticText, 29, "label"),
        (R::Heading(2), 83, "heading"),
        (R::Dialog, 16, "dialog"),
        (R::AlertDialog, 2, "alert"),
        (R::Alert, 2, "alert"),
        (R::Tooltip, 64, "tool tip"),
        (R::Table, 55, "table"),
        (R::Row, 90, "table row"),
        (R::Cell, 56, "table cell"),
        (R::ColumnHeader, 10, "column header"),
        (R::Tree, 65, "tree"),
        (R::TreeItem, 91, "tree item"),
        (R::ProgressBar, 42, "progress bar"),
        (R::Link, 88, "link"),
        (R::Image, 27, "image"),
        (R::ScrollArea, 49, "scroll pane"),
        (R::Status, 54, "status bar"),
        (R::Terminal, 60, "terminal"),
        (R::Document, 49, "scroll pane"),
        (R::Separator, 50, "separator"),
        (R::Toolbar, 63, "tool bar"),
    ];
    for (r, n, name) in table {
        assert_eq!(atspi_role(*r), *n, "{r:?}");
        assert_eq!(role_name(*n), *name, "{r:?}");
    }
    assert_eq!(role::APPLICATION, 75);
    assert_eq!(role::FRAME, 23);
    assert_eq!(role_name(9999), "unknown");
}

#[test]
fn state_bit_positions_match_atspi_enum() {
    let table = [
        (state::ACTIVE, 1, "active"),
        (state::CHECKED, 4, "checked"),
        (state::COLLAPSED, 5, "collapsed"),
        (state::EDITABLE, 7, "editable"),
        (state::ENABLED, 8, "enabled"),
        (state::EXPANDABLE, 9, "expandable"),
        (state::EXPANDED, 10, "expanded"),
        (state::FOCUSABLE, 11, "focusable"),
        (state::FOCUSED, 12, "focused"),
        (state::MODAL, 16, "modal"),
        (state::MULTI_LINE, 17, "multi-line"),
        (state::OPAQUE, 19, "opaque"),
        (state::PRESSED, 20, "pressed"),
        (state::SELECTABLE, 22, "selectable"),
        (state::SELECTED, 23, "selected"),
        (state::SENSITIVE, 24, "sensitive"),
        (state::SHOWING, 25, "showing"),
        (state::SINGLE_LINE, 26, "single-line"),
        (state::VISIBLE, 30, "visible"),
        (state::INDETERMINATE, 32, "indeterminate"),
        (state::REQUIRED, 33, "required"),
        (state::INVALID_ENTRY, 36, "invalid-entry"),
        (state::CHECKABLE, 41, "checkable"),
        (state::HAS_POPUP, 42, "has-popup"),
        (state::READ_ONLY, 43, "read-only"),
    ];
    for (bit, n, name) in table {
        assert_eq!(bit, n);
        assert_eq!(state_name(bit), name);
    }
    assert_eq!(state_words((1 << 12) | (1 << 33)), [1 << 12, 1 << 1]);
}

fn leaf(id: u64, label: &str, sem: Semantics, y: f32) -> LayoutNode {
    let mut n = LayoutNode::new(
        WidgetId::from_raw(id),
        label,
        WidgetRole::Control,
        Rect::new(10., y, 100., 20.),
    );
    n.semantics = Some(sem);
    n
}

fn sample_layout(focused_checked: bool) -> LayoutNode {
    let mut root = LayoutNode::new(
        WidgetId::from_raw(1),
        "",
        WidgetRole::Container,
        Rect::new(0., 0., 400., 300.),
    );
    root.children.push(leaf(
        2,
        "Save",
        Semantics::new(AccessRole::Button).with_shortcut("Ctrl+S"),
        10.,
    ));
    root.children.push(leaf(
        3,
        "Volume",
        Semantics::new(AccessRole::Slider).with_range(5., 0., 10., 1.),
        40.,
    ));
    root.children.push(leaf(
        4,
        "Name",
        Semantics::new(AccessRole::TextBox).with_text_value("héllo"),
        70.,
    ));
    root.children.push(leaf(
        5,
        "Alerts",
        Semantics::new(AccessRole::Checkbox).checked(if focused_checked {
            Toggled::True
        } else {
            Toggled::False
        }),
        100.,
    ));
    let mut tabs = leaf(6, "Tabs", Semantics::new(AccessRole::TabList), 130.);
    tabs.children.push(leaf(
        7,
        "One",
        Semantics::new(AccessRole::Tab).selected(true),
        130.,
    ));
    tabs.children.push(leaf(
        8,
        "Two",
        Semantics::new(AccessRole::Tab).selected(false),
        130.,
    ));
    root.children.push(tabs);
    root.children.push(leaf(
        9,
        "Status",
        Semantics::new(AccessRole::Status)
            .live(LivePoliteness::Polite)
            .with_text_value("Ready"),
        160.,
    ));
    root
}

#[test]
fn node_state_and_actions() {
    let tree = AccessibilityTree::from_layout(&sample_layout(true), Some(WidgetId::from_raw(5)));
    let cb = tree.find(WidgetId::from_raw(5)).expect("checkbox");
    let bits = state_bits(cb);
    for b in [
        state::ENABLED,
        state::SENSITIVE,
        state::SHOWING,
        state::VISIBLE,
        state::CHECKABLE,
        state::CHECKED,
        state::FOCUSED,
        state::FOCUSABLE,
    ] {
        assert!(bits & (1 << b) != 0, "{}", state_name(b));
    }
    assert_eq!(bits & (1 << state::INDETERMINATE), 0);
    let tb = tree.find(WidgetId::from_raw(4)).expect("textbox");
    let b = state_bits(tb);
    assert!(b & (1 << state::EDITABLE) != 0 && b & (1 << state::SINGLE_LINE) != 0);
    let names: Vec<_> = node_actions(tree.find(WidgetId::from_raw(3)).expect("slider"))
        .iter()
        .map(|a| a.0)
        .collect();
    assert_eq!(names, ["increment", "decrement"]);
    assert_eq!(
        node_actions(tree.find(WidgetId::from_raw(2)).expect("button"))[0].0,
        "click"
    );
}

#[test]
fn object_paths_round_trip() {
    for o in [
        Obj::Root,
        Obj::Window,
        Obj::Node(WidgetId::from_raw(42)),
        Obj::Node(WidgetId::from_raw(u64::MAX)),
    ] {
        assert_eq!(Obj::from_path(&o.path()), Some(o));
    }
    assert_eq!(Obj::from_path("/other/42"), None);
    assert_eq!(Obj::from_path("/org/a11y/atspi/accessible/4x"), None);
    assert_eq!(Obj::from_path("/org/a11y/atspi/accessible/"), None);
}

// --- end-to-end -----------------------------------------------------------------------------

struct Harness {
    adapter: AtspiAdapter,
    peer: Connection,
    actions: Vec<(WidgetId, AccessAction)>,
}

impl Harness {
    fn new() -> Self {
        let (a, b) = UnixStream::pair().expect("pair");
        let adapter = AtspiAdapter::with_connection(
            Connection::from_authenticated(a).expect("conn"),
            "Demo App",
        )
        .expect("adapter");
        let peer = Connection::from_authenticated(b).expect("peer");
        Self {
            adapter,
            peer,
            actions: Vec::new(),
        }
    }

    fn settle(&mut self) {
        let acts = self.adapter.pump().expect("pump");
        self.actions.extend(acts);
        self.peer.pump().expect("peer pump");
    }

    fn inbox(&mut self) -> Vec<Message> {
        self.settle();
        std::iter::from_fn(|| self.peer.next_message()).collect()
    }

    fn call(&mut self, id: Obj, iface: &str, member: &str, body: Vec<Value>) -> Message {
        self.call_path(&id.path(), iface, member, body)
    }

    fn call_path(&mut self, path: &str, iface: &str, member: &str, body: Vec<Value>) -> Message {
        let m = Message::method_call(Some(":1.0"), path, Some(iface), member).with_body(body);
        let serial = self.peer.send(m).expect("send");
        self.settle();
        loop {
            let Some(r) = self.peer.next_message() else {
                panic!("no reply to {member}")
            };
            if r.reply_serial == Some(serial) {
                return r;
            }
        }
    }

    fn n(id: u64) -> Obj {
        Obj::Node(WidgetId::from_raw(id))
    }
}

fn ready(h: &mut Harness) {
    h.adapter.set_title("Demo Window");
    h.adapter
        .update(&sample_layout(false), None)
        .expect("update");
    h.inbox();
}

#[test]
fn registers_with_embed_and_learns_parent() {
    let mut h = Harness::new();
    h.settle();
    let embed = h.peer.next_message().expect("embed call");
    assert!(embed.is_call("org.a11y.atspi.Socket", "Embed"));
    assert_eq!(
        embed.destination.as_deref(),
        Some("org.a11y.atspi.Registry")
    );
    assert_eq!(embed.path.as_deref(), Some(ROOT_PATH));
    assert_eq!(embed.body, vec![Value::object_ref(":1.0", ROOT_PATH)]);
    let mut reply = Message::method_return(
        &embed,
        vec![Value::object_ref(":1.1", "/org/a11y/atspi/accessible/root")],
    );
    reply.serial = 77;
    h.peer.send(reply).expect("send");
    ready(&mut h);
    let r = h.call(
        Obj::Root,
        "org.freedesktop.DBus.Properties",
        "Get",
        vec![Value::string(A), Value::string("Parent")],
    );
    assert_eq!(
        r.body,
        vec![Value::variant(Value::object_ref(
            ":1.1",
            "/org/a11y/atspi/accessible/root"
        ))]
    );
}

#[test]
fn accessible_interface_replies() {
    let mut h = Harness::new();
    ready(&mut h);
    let root = h.call(Obj::Root, A, "GetChildren", vec![]);
    assert_eq!(root.body_signature(), "a(so)");
    assert_eq!(
        root.body[0],
        Value::Array(
            Type::Struct(vec![Type::String, Type::ObjectPath]),
            vec![Value::object_ref(":1.0", Obj::Window.path())]
        )
    );
    let win = h.call(Obj::Window, A, "GetRole", vec![]);
    assert_eq!(win.body, vec![Value::UInt32(23)]);
    let kids = h.call(Harness::n(1), A, "GetChildren", vec![]);
    assert_eq!(kids.body[0].as_array().map(<[Value]>::len), Some(6));
    let role = h.call(Harness::n(2), A, "GetRole", vec![]);
    assert_eq!(role.body, vec![Value::UInt32(43)]);
    let name = h.call(
        Harness::n(2),
        "org.freedesktop.DBus.Properties",
        "Get",
        vec![Value::string(A), Value::string("Name")],
    );
    assert_eq!(name.body, vec![Value::variant(Value::string("Save"))]);
    let rn = h.call(Harness::n(2), A, "GetRoleName", vec![]);
    assert_eq!(rn.body, vec![Value::string("push button")]);
    let st = h.call(Harness::n(2), A, "GetState", vec![]);
    assert_eq!(st.body_signature(), "au");
    let words = st.body[0].as_array().expect("array");
    assert_eq!(words.len(), 2);
    assert!(words[0].as_u32().expect("w") & (1 << state::ENABLED) != 0);
    assert_eq!(
        h.call(Harness::n(8), A, "GetIndexInParent", vec![]).body,
        vec![Value::Int32(1)]
    );
    let parent = h.call(
        Harness::n(8),
        "org.freedesktop.DBus.Properties",
        "Get",
        vec![Value::string(A), Value::string("Parent")],
    );
    assert_eq!(
        parent.body,
        vec![Value::variant(Value::object_ref(
            ":1.0",
            Harness::n(6).path()
        ))]
    );
    let child = h.call(Harness::n(6), A, "GetChildAtIndex", vec![Value::Int32(1)]);
    assert_eq!(
        child.body,
        vec![Value::object_ref(":1.0", Harness::n(8).path())]
    );
    assert_eq!(
        h.call(Harness::n(6), A, "GetChildAtIndex", vec![Value::Int32(9)])
            .kind,
        MessageType::Error
    );
    let ifaces = h.call(Harness::n(3), A, "GetInterfaces", vec![]);
    let names: Vec<&str> = ifaces.body[0]
        .as_array()
        .expect("as")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(names.contains(&"org.a11y.atspi.Value") && names.contains(&"org.a11y.atspi.Component"));
    let attrs = h.call(Harness::n(2), A, "GetAttributes", vec![]);
    assert_eq!(attrs.body_signature(), "a{ss}");
    assert_eq!(
        h.call(Obj::Node(WidgetId::from_raw(999)), A, "GetRole", vec![])
            .error_name
            .as_deref(),
        Some("org.freedesktop.DBus.Error.UnknownObject")
    );
    let app = h.call(Harness::n(4), A, "GetApplication", vec![]);
    assert_eq!(app.body, vec![Value::object_ref(":1.0", ROOT_PATH)]);
}

#[test]
fn component_geometry() {
    let mut h = Harness::new();
    ready(&mut h);
    let ext = h.call(
        Harness::n(2),
        "org.a11y.atspi.Component",
        "GetExtents",
        vec![Value::UInt32(0)],
    );
    assert_eq!(ext.body_signature(), "(iiii)");
    assert_eq!(
        ext.body[0],
        Value::Struct(vec![
            Value::Int32(10),
            Value::Int32(10),
            Value::Int32(100),
            Value::Int32(20)
        ])
    );
    let c = |h: &mut Harness, x, y| {
        h.call(
            Harness::n(2),
            "org.a11y.atspi.Component",
            "Contains",
            vec![Value::Int32(x), Value::Int32(y), Value::UInt32(0)],
        )
        .body
    };
    assert_eq!(c(&mut h, 10, 10), vec![Value::Bool(true)]);
    assert_eq!(
        c(&mut h, 110, 10),
        vec![Value::Bool(false)],
        "right edge is exclusive"
    );
    let at = h.call(
        Obj::Window,
        "org.a11y.atspi.Component",
        "GetAccessibleAtPoint",
        vec![Value::Int32(20), Value::Int32(45), Value::UInt32(0)],
    );
    assert_eq!(
        at.body,
        vec![Value::object_ref(":1.0", Harness::n(3).path())]
    );
    let none = h.call(
        Obj::Window,
        "org.a11y.atspi.Component",
        "GetAccessibleAtPoint",
        vec![Value::Int32(-5), Value::Int32(-5), Value::UInt32(0)],
    );
    assert_eq!(
        none.body,
        vec![Value::object_ref("", "/org/a11y/atspi/null")]
    );
    h.adapter
        .set_window_origin(rusty_gui::Point::new(100., 200.));
    let ext = h.call(
        Harness::n(2),
        "org.a11y.atspi.Component",
        "GetExtents",
        vec![Value::UInt32(0)],
    );
    assert_eq!(
        ext.body[0].as_struct().and_then(|f| f[0].as_i32()),
        Some(110)
    );
    let win = h.call(
        Harness::n(2),
        "org.a11y.atspi.Component",
        "GetExtents",
        vec![Value::UInt32(1)],
    );
    assert_eq!(
        win.body[0].as_struct().and_then(|f| f[0].as_i32()),
        Some(10)
    );
}

#[test]
fn actions_route_to_the_ui() {
    let mut h = Harness::new();
    ready(&mut h);
    let act = "org.a11y.atspi.Action";
    assert_eq!(
        h.call(
            Harness::n(2),
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![Value::string(act), Value::string("NActions")]
        )
        .body,
        vec![Value::variant(Value::Int32(1))]
    );
    assert_eq!(
        h.call(Harness::n(2), act, "GetName", vec![Value::Int32(0)])
            .body,
        vec![Value::string("click")]
    );
    assert_eq!(
        h.call(Harness::n(2), act, "DoAction", vec![Value::Int32(0)])
            .body,
        vec![Value::Bool(true)]
    );
    assert_eq!(
        h.call(Harness::n(2), act, "DoAction", vec![Value::Int32(5)])
            .body,
        vec![Value::Bool(false)]
    );
    assert_eq!(
        h.call(Harness::n(3), act, "DoAction", vec![Value::Int32(0)])
            .body,
        vec![Value::Bool(true)]
    );
    assert_eq!(
        h.call(
            Harness::n(4),
            "org.a11y.atspi.Component",
            "GrabFocus",
            vec![]
        )
        .body,
        vec![Value::Bool(true)]
    );
    assert_eq!(
        h.actions,
        vec![
            (WidgetId::from_raw(2), AccessAction::Press),
            (WidgetId::from_raw(3), AccessAction::Increment),
            (WidgetId::from_raw(4), AccessAction::Focus),
        ]
    );
    // A button has no Value interface.
    let err = h.call(
        Harness::n(2),
        "org.a11y.atspi.Value",
        "GetMinimumValue",
        vec![],
    );
    assert_eq!(
        err.error_name.as_deref(),
        Some("org.freedesktop.DBus.Error.UnknownInterface")
    );
}

#[test]
fn value_text_and_selection() {
    let mut h = Harness::new();
    ready(&mut h);
    let value = "org.a11y.atspi.Value";
    let get = |h: &mut Harness, p: &str| {
        h.call(
            Harness::n(3),
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![Value::string(value), Value::string(p)],
        )
        .body
    };
    assert_eq!(
        get(&mut h, "CurrentValue"),
        vec![Value::variant(Value::Double(5.))]
    );
    assert_eq!(
        get(&mut h, "MaximumValue"),
        vec![Value::variant(Value::Double(10.))]
    );
    assert_eq!(
        get(&mut h, "MinimumIncrement"),
        vec![Value::variant(Value::Double(1.))]
    );
    let set = h.call(
        Harness::n(3),
        "org.freedesktop.DBus.Properties",
        "Set",
        vec![
            Value::string(value),
            Value::string("CurrentValue"),
            Value::variant(Value::Double(7.5)),
        ],
    );
    assert_eq!(set.kind, MessageType::MethodReturn);
    assert_eq!(
        h.actions,
        vec![(WidgetId::from_raw(3), AccessAction::SetValueNumber(7.5))]
    );
    h.actions.clear();
    let ro = h.call(
        Harness::n(3),
        "org.freedesktop.DBus.Properties",
        "Set",
        vec![
            Value::string(value),
            Value::string("MaximumValue"),
            Value::variant(Value::Double(1.)),
        ],
    );
    assert_eq!(
        ro.error_name.as_deref(),
        Some("org.freedesktop.DBus.Error.PropertyReadOnly")
    );

    let text = "org.a11y.atspi.Text";
    assert_eq!(
        h.call(
            Harness::n(4),
            text,
            "GetText",
            vec![Value::Int32(1), Value::Int32(3)]
        )
        .body,
        vec![Value::string("él")]
    );
    assert_eq!(
        h.call(
            Harness::n(4),
            text,
            "GetText",
            vec![Value::Int32(0), Value::Int32(-1)]
        )
        .body,
        vec![Value::string("héllo")]
    );
    assert_eq!(
        h.call(
            Harness::n(4),
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![Value::string(text), Value::string("CharacterCount")]
        )
        .body,
        vec![Value::variant(Value::Int32(5))]
    );
    let ed = "org.a11y.atspi.EditableText";
    h.call(
        Harness::n(4),
        ed,
        "SetTextContents",
        vec![Value::string("new")],
    );
    h.call(
        Harness::n(4),
        ed,
        "InsertText",
        vec![Value::Int32(1), Value::string("XY"), Value::Int32(2)],
    );
    h.call(
        Harness::n(4),
        ed,
        "DeleteText",
        vec![Value::Int32(0), Value::Int32(2)],
    );
    assert_eq!(
        h.actions,
        vec![
            (
                WidgetId::from_raw(4),
                AccessAction::SetValueText("new".into())
            ),
            (
                WidgetId::from_raw(4),
                AccessAction::SetValueText("hXYéllo".into())
            ),
            (
                WidgetId::from_raw(4),
                AccessAction::SetValueText("llo".into())
            ),
        ]
    );

    let sel = "org.a11y.atspi.Selection";
    assert_eq!(
        h.call(
            Harness::n(6),
            "org.freedesktop.DBus.Properties",
            "Get",
            vec![Value::string(sel), Value::string("NSelectedChildren")]
        )
        .body,
        vec![Value::variant(Value::Int32(1))]
    );
    assert_eq!(
        h.call(
            Harness::n(6),
            sel,
            "GetSelectedChild",
            vec![Value::Int32(0)]
        )
        .body,
        vec![Value::object_ref(":1.0", Harness::n(7).path())]
    );
    assert_eq!(
        h.call(Harness::n(6), sel, "IsChildSelected", vec![Value::Int32(1)])
            .body,
        vec![Value::Bool(false)]
    );
    h.actions.clear();
    assert_eq!(
        h.call(Harness::n(6), sel, "SelectChild", vec![Value::Int32(1)])
            .body,
        vec![Value::Bool(true)]
    );
    assert_eq!(
        h.actions,
        vec![(WidgetId::from_raw(8), AccessAction::Press)]
    );
}

#[test]
fn introspection_peer_and_getall() {
    let mut h = Harness::new();
    ready(&mut h);
    let x = h.call(
        Harness::n(1),
        "org.freedesktop.DBus.Introspectable",
        "Introspect",
        vec![],
    );
    let xml = x.body[0].as_str().expect("xml").to_owned();
    assert!(xml.contains("org.a11y.atspi.Accessible") && xml.contains("<node name=\"2\"/>"));
    // The registry checks the application connection at /, outside the accessible tree.
    let ping = h.call_path("/", "org.freedesktop.DBus.Peer", "Ping", vec![]);
    assert_eq!(ping.kind, MessageType::MethodReturn);
    let all = h.call(
        Obj::Root,
        "org.freedesktop.DBus.Properties",
        "GetAll",
        vec![Value::string("org.a11y.atspi.Application")],
    );
    assert_eq!(all.body_signature(), "a{sv}");
    assert_eq!(
        h.call(Obj::Root, A, "GetRoleName", vec![]).body,
        vec![Value::string("application")]
    );
    let name = h.call(
        Obj::Root,
        "org.freedesktop.DBus.Properties",
        "Get",
        vec![Value::string(A), Value::string("Name")],
    );
    assert_eq!(name.body, vec![Value::variant(Value::string("Demo App"))]);
    let bad = Message::method_call(Some(":1.0"), "/not/ours", Some(A), "GetRole");
    h.peer.send(bad).expect("send");
    let msgs = h.inbox();
    assert_eq!(
        msgs[0].error_name.as_deref(),
        Some("org.freedesktop.DBus.Error.UnknownObject")
    );
}

fn signals(msgs: &[Message]) -> Vec<(String, String, String)> {
    msgs.iter()
        .filter(|m| m.kind == MessageType::Signal)
        .map(|m| {
            (
                m.member.clone().unwrap_or_default(),
                m.path.clone().unwrap_or_default(),
                m.body
                    .first()
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            )
        })
        .collect()
}

#[test]
fn emits_events_from_tree_diffs() {
    let mut h = Harness::new();
    h.adapter
        .update(&sample_layout(false), None)
        .expect("update");
    let first = h.inbox();
    let sigs = signals(&first);
    assert!(sigs.iter().any(|s| s.0 == "Create"));
    assert!(
        first
            .iter()
            .all(|m| m.kind != MessageType::Signal || m.body_signature() == "siiva{sv}")
    );
    // Focus + checked + name + value + new child + removed child + live announcement.
    let mut next = sample_layout(true);
    next.children[0].label = "Save as".into();
    if let Some(s) = next.children[0].semantics.as_mut() {
        s.name = Some("Save as".into());
    }
    next.children[1].semantics =
        Some(Semantics::new(AccessRole::Slider).with_range(6., 0., 10., 1.));
    next.children[4].children.pop();
    next.children
        .push(leaf(20, "New", Semantics::new(AccessRole::Button), 190.));
    next.children[5].semantics = Some(
        Semantics::new(AccessRole::Status)
            .live(LivePoliteness::Assertive)
            .with_text_value("Saved"),
    );
    h.adapter
        .update(&next, Some(WidgetId::from_raw(5)))
        .expect("update");
    let sigs = signals(&h.inbox());
    let has =
        |m: &str, p: Obj, d: &str| sigs.iter().any(|s| s.0 == m && s.1 == p.path() && s.2 == d);
    assert!(
        has("PropertyChange", Harness::n(2), "accessible-name"),
        "{sigs:?}"
    );
    assert!(has("PropertyChange", Harness::n(3), "accessible-value"));
    assert!(has("StateChanged", Harness::n(5), "checked"));
    assert!(has("StateChanged", Harness::n(5), "focused"));
    assert!(has("ChildrenChanged", Harness::n(1), "add"));
    assert!(has("ChildrenChanged", Harness::n(6), "remove"));
    assert!(has("Announcement", Harness::n(9), ""));
    // Focus leaving removes the focused state from the old node.
    h.adapter
        .update(&next, Some(WidgetId::from_raw(2)))
        .expect("update");
    let msgs = h.inbox();
    let focus: Vec<_> = msgs
        .iter()
        .filter(|m| m.member.as_deref() == Some("StateChanged"))
        .collect();
    assert_eq!(focus.len(), 2);
    assert_eq!(
        focus[0].path.as_deref(),
        Some(Harness::n(5).path().as_str())
    );
    assert_eq!(focus[0].body[1], Value::Int32(0));
    assert_eq!(focus[1].body[1], Value::Int32(1));
    // Identical tree: nothing emitted.
    h.adapter
        .update(&next, Some(WidgetId::from_raw(2)))
        .expect("update");
    assert!(h.inbox().is_empty());
}

#[test]
fn announcement_politeness_and_text_events() {
    let mut h = Harness::new();
    h.adapter
        .update(&sample_layout(false), None)
        .expect("update");
    h.inbox();
    let mut next = sample_layout(false);
    next.children[2].semantics = Some(Semantics::new(AccessRole::TextBox).with_text_value("bye"));
    next.children[5].semantics = Some(
        Semantics::new(AccessRole::Status)
            .live(LivePoliteness::Assertive)
            .with_text_value("Boom"),
    );
    h.adapter.update(&next, None).expect("update");
    let msgs = h.inbox();
    let ann = msgs
        .iter()
        .find(|m| m.member.as_deref() == Some("Announcement"))
        .expect("announcement");
    assert_eq!(ann.body[1], Value::Int32(2));
    assert_eq!(ann.body[3], Value::variant(Value::string("Boom")));
    let kinds: Vec<_> = msgs
        .iter()
        .filter(|m| m.member.as_deref() == Some("TextChanged"))
        .filter_map(|m| m.body[0].as_str())
        .collect();
    assert_eq!(kinds, ["delete", "insert"]);
}

#[test]
fn garbage_from_the_bus_is_survivable() {
    use std::io::Write;
    let (a, mut b) = UnixStream::pair().expect("pair");
    let mut adapter =
        AtspiAdapter::with_connection(Connection::from_authenticated(a).expect("conn"), "x")
            .expect("adapter");
    b.write_all(&[7u8; 64]).expect("write");
    assert!(
        adapter.pump().is_err(),
        "protocol error surfaces instead of panicking"
    );
}

#[test]
fn a_secret_field_never_exports_text_or_takes_partial_edits() {
    let mut h = Harness::new();
    let mut layout = sample_layout(false);
    layout.children.push(leaf(
        20,
        "API key",
        Semantics::new(AccessRole::TextBox).protected(true),
        190.,
    ));
    h.adapter.update(&layout, None).expect("update");
    h.inbox();
    let text = "org.a11y.atspi.Text";
    let ed = "org.a11y.atspi.EditableText";
    let body = vec![Value::Int32(0), Value::Int32(-1)];
    assert_eq!(
        h.call(Harness::n(20), text, "GetText", body).body,
        vec![Value::string("")]
    );
    let insert = vec![Value::Int32(0), Value::string("x"), Value::Int32(1)];
    assert_eq!(
        h.call(Harness::n(20), ed, "InsertText", insert).body,
        vec![Value::Bool(false)]
    );
    let delete = vec![Value::Int32(0), Value::Int32(1)];
    assert_eq!(
        h.call(Harness::n(20), ed, "DeleteText", delete).body,
        vec![Value::Bool(false)]
    );
    assert!(h.actions.is_empty());
}

#[test]
fn disabled_fields_and_non_numbers_are_refused() {
    let mut h = Harness::new();
    let mut layout = sample_layout(false);
    layout.children[2].semantics = Some(
        Semantics::new(AccessRole::TextBox)
            .with_text_value("locked")
            .disabled(true),
    );
    h.adapter.update(&layout, None).expect("update");
    h.inbox();
    let ed = "org.a11y.atspi.EditableText";
    let body = vec![Value::string("new")];
    assert_eq!(
        h.call(Harness::n(4), ed, "SetTextContents", body).body,
        vec![Value::Bool(false)]
    );
    let set = |h: &mut Harness, v: f64| {
        h.call(
            Harness::n(3),
            "org.freedesktop.DBus.Properties",
            "Set",
            vec![
                Value::string("org.a11y.atspi.Value"),
                Value::string("CurrentValue"),
                Value::variant(Value::Double(v)),
            ],
        )
    };
    assert_eq!(set(&mut h, f64::NAN).kind, MessageType::Error);
    assert!(h.actions.is_empty());
    set(&mut h, 99.);
    assert_eq!(
        h.actions,
        vec![(WidgetId::from_raw(3), AccessAction::SetValueNumber(10.))]
    );
}

#[test]
fn a_nul_in_remote_text_does_not_end_accessibility() {
    let mut h = Harness::new();
    let mut layout = sample_layout(false);
    layout.children[0].label = "a\0b".into();
    h.adapter.set_title("t\0t");
    h.adapter.update(&layout, None).expect("update");
    h.inbox();
    let reply = h.call(
        Harness::n(2),
        "org.freedesktop.DBus.Properties",
        "Get",
        vec![Value::string(A), Value::string("Name")],
    );
    assert_eq!(
        reply.body,
        vec![Value::variant(Value::string("a<U+0000>b"))]
    );
}

#[test]
fn a_visible_label_and_its_control_point_at_each_other() {
    let mut h = Harness::new();
    let mut layout = sample_layout(false);
    let label = LayoutNode::new(
        WidgetId::from_raw(20),
        "Output volume",
        WidgetRole::Text,
        Rect::new(120., 40., 80., 20.),
    );
    let slider = layout.children.remove(1).labelled_by(&label);
    layout.children.extend([label, slider]);
    h.adapter.update(&layout, None).expect("update");
    h.inbox();
    let link = |kind, to: Obj| {
        let target = Type::Struct(vec![Type::String, Type::ObjectPath]);
        let refs = Value::Array(target.clone(), vec![Value::object_ref(":1.0", to.path())]);
        Value::Array(
            Type::Struct(vec![Type::UInt32, Type::Array(Box::new(target))]),
            vec![Value::Struct(vec![Value::UInt32(kind), refs])],
        )
    };
    let slider = h.call(Harness::n(3), A, "GetRelationSet", vec![]);
    assert_eq!(slider.body_signature(), "a(ua(so))");
    assert_eq!(slider.body, vec![link(2, Harness::n(20))]);
    let label = h.call(Harness::n(20), A, "GetRelationSet", vec![]);
    assert_eq!(label.body, vec![link(1, Harness::n(3))]);
    let other = h.call(Harness::n(2), A, "GetRelationSet", vec![]);
    assert_eq!(other.body[0].as_array().map(<[Value]>::len), Some(0));
}

/// What Orca asks and hears while a person writes, deletes, moves by the letter and marks a word.
#[test]
fn a_person_writes_and_corrects_a_message_by_ear() {
    let mut h = Harness::new();
    let typed = |text: &str, caret: std::ops::Range<usize>| {
        let mut layout = sample_layout(false);
        layout.children[2].semantics = Some(
            Semantics::new(AccessRole::MultilineTextBox)
                .with_text_value(text)
                .with_text_selection(caret),
        );
        layout
    };
    let field = Some(WidgetId::from_raw(4));
    let show = |h: &mut Harness, text: &str, caret| {
        h.adapter
            .update(&typed(text, caret), field)
            .expect("update");
        let news = h.inbox();
        let news = news
            .iter()
            .filter(|m| m.member.as_deref().is_some_and(|m| m.starts_with("Text")));
        news.map(|m| {
            let word = |i: usize| match &m.body[i] {
                Value::Variant(v) => v.as_str().unwrap_or_default().to_owned(),
                v => v
                    .as_str()
                    .map_or_else(|| format!("{:?}", v.as_i32().unwrap_or(-1)), str::to_owned),
            };
            let what = m.member.clone().unwrap_or_default();
            format!("{what} {} {} {}", word(0), word(1), word(3))
        })
        .collect::<Vec<_>>()
    };
    show(&mut h, "Für", 4..4);
    // One letter is one letter, not the whole message again.
    assert_eq!(
        show(&mut h, "Für d", 6..6),
        ["TextChanged insert 3  d", "TextCaretMoved  5 "]
    );
    assert_eq!(
        show(&mut h, "Für ", 5..5),
        ["TextChanged delete 4 d", "TextCaretMoved  4 "]
    );
    assert_eq!(show(&mut h, "Für ", 1..1), ["TextCaretMoved  1 "]);
    let text = "org.a11y.atspi.Text";
    let ask = |h: &mut Harness, member: &str, body: Vec<Value>| {
        h.call(Harness::n(4), text, member, body).body
    };
    let int = Value::Int32;
    assert_eq!(
        ask(&mut h, "GetStringAtOffset", vec![int(1), Value::UInt32(0)]),
        [Value::string("ü"), int(1), int(2)]
    );
    assert_eq!(
        ask(&mut h, "GetStringAtOffset", vec![int(1), Value::UInt32(1)]),
        [Value::string("Für "), int(0), int(4)]
    );
    // Marked from the end to the front, the caret is at the front.
    let marked = show(&mut h, "Für ", 0..1);
    assert_eq!(marked, ["TextCaretMoved  0 ", "TextSelectionChanged  0 "]);
    assert_eq!(ask(&mut h, "GetCaretOffset", vec![]), [int(0)]);
    assert_eq!(ask(&mut h, "GetSelection", vec![int(0)]), [int(0), int(1)]);
    h.actions.clear();
    ask(&mut h, "SetCaretOffset", vec![int(2)]);
    assert_eq!(
        h.actions,
        [(WidgetId::from_raw(4), AccessAction::SetTextSelection(3..3))]
    );
}

/// A label is read by the word and the letter too, for a name or a command that has to be spelled.
#[test]
fn a_line_of_a_label_can_be_spelled() {
    let mut h = Harness::new();
    let mut layout = sample_layout(false);
    let mut label = leaf(
        20,
        "",
        Semantics::new(AccessRole::StaticText).named("cd src\nls"),
        200.,
    );
    label.role = WidgetRole::Text;
    layout.children.push(label);
    h.adapter.update(&layout, None).expect("update");
    h.inbox();
    let text = "org.a11y.atspi.Text";
    let body = vec![Value::Int32(8), Value::UInt32(3)];
    let line = h.call(Harness::n(20), text, "GetStringAtOffset", body).body;
    assert_eq!(line[0], Value::string("ls"));
    let body = vec![Value::Int32(7), Value::Int32(9), Value::UInt32(1)];
    let place = h.call(Harness::n(20), text, "GetRangeExtents", body).body;
    assert_eq!(place, [10, 210, 100, 10].map(Value::Int32));
}

#[test]
fn opening_the_window_or_coming_back_starts_at_what_has_the_keyboard() {
    let mut h = Harness::new();
    let on = Some(WidgetId::from_raw(2));
    let button = Harness::n(2).path();
    h.adapter.update(&sample_layout(false), on).expect("update");
    let opened = signals(&h.inbox());
    assert!(
        opened.iter().any(|s| s.1 == button && s.2 == "focused"),
        "{opened:?}"
    );
    let mut turn = |on: bool| {
        h.adapter.set_active(on).expect("bus");
        h.adapter
            .update(&sample_layout(false), Some(WidgetId::from_raw(2)))
            .expect("update");
        signals(&h.inbox())
    };
    assert_eq!(turn(true), []);
    let away = turn(false);
    assert_eq!(away[0].0, "Deactivate");
    let back = turn(true);
    assert_eq!(back[0].0, "Activate");
    assert!(
        back.iter().any(|s| s.1 == button && s.2 == "focused"),
        "{back:?}"
    );
}

/// A panel that came on the screen beside the window took the reader away from it.
#[test]
fn a_window_that_opens_without_the_keyboard_does_not_call_the_reader() {
    let mut h = Harness::new();
    let on = Some(WidgetId::from_raw(2));
    h.adapter.set_active(false).expect("bus");
    h.adapter.update(&sample_layout(false), on).expect("update");
    let opened = signals(&h.inbox());
    assert_eq!(opened.len(), 1, "{opened:?}");
    assert_eq!(opened[0].0, "Create");
}

/// Orca asks for the table around a cell, its place there and the name of its column.
#[test]
fn a_cell_says_its_place_and_the_name_of_its_column() {
    use AccessRole as R;
    let part = |id, label: &str, role, y, children| {
        leaf(id, label, Semantics::new(role), y).with_children(children)
    };
    let row = |id: u64, name: &str, cells: [&str; 2], y| {
        let cells = cells.iter().zip(1..);
        let cells = cells.map(|(text, n)| part(id + n, text, R::Cell, y, vec![]));
        part(id, name, R::Row, y, cells.collect())
    };
    let table = part(
        10,
        "Weather",
        R::Table,
        0.,
        vec![
            part(11, "City", R::ColumnHeader, 0., vec![]),
            part(12, "Rain", R::ColumnHeader, 0., vec![]),
            row(20, "Bergen", ["Bergen", "2250 mm"], 20.),
            row(30, "Seville", ["Seville", "530 mm"], 40.),
        ],
    );
    let mut h = Harness::new();
    h.adapter.update(&table, None).expect("update");
    h.inbox();
    let table = "org.a11y.atspi.Table";
    let ask =
        |h: &mut Harness, member: &str, body| h.call(Harness::n(10), table, member, body).body;
    let element = |id| vec![Value::object_ref(":1.0", Harness::n(id).path())];
    let at = |row, column| vec![Value::Int32(row), Value::Int32(column)];
    assert_eq!(ask(&mut h, "GetAccessibleAt", at(2, 1)), element(32));
    let header = ask(&mut h, "GetColumnHeader", vec![Value::Int32(1)]);
    assert_eq!(header, element(12));
    let place = h.call(
        Harness::n(32),
        "org.freedesktop.DBus.Properties",
        "Get",
        vec![
            Value::string("org.a11y.atspi.TableCell"),
            Value::string("Position"),
        ],
    );
    let place = place.body;
    assert_eq!(place, vec![Value::variant(Value::Struct(at(2, 1)))]);
}

/// Orca said only "Place combo box", and not which one is chosen.
#[test]
fn a_folded_list_says_what_is_chosen() {
    let semantics = Semantics::new(AccessRole::ComboBox).with_text_value("Bergen");
    let mut h = Harness::new();
    let list = leaf(10, "Place", semantics, 0.);
    h.adapter.update(&list, None).expect("update");
    h.inbox();
    let said = h.call(Harness::n(10), A, "GetAttributes", vec![]).body;
    let said = format!("{said:?}");
    assert!(
        said.contains("valuetext") && said.contains("Bergen"),
        "{said}"
    );
}

/// Orca read a whole page of answers before the one the keyboard went to: it says all the text in
/// a panel around the focus.
#[test]
fn a_page_of_answers_is_not_read_out_on_the_way_to_one() {
    let part = |id, label: &str, role, children| {
        leaf(id, label, Semantics::new(role), 0.).with_children(children)
    };
    let text = part(
        13,
        "The filter is in place.",
        AccessRole::StaticText,
        vec![],
    );
    let answer = part(12, "Agent", AccessRole::Group, vec![text]);
    let page = part(11, "Transcript", AccessRole::Document, vec![answer]);
    let pane = part(10, "Pagination", AccessRole::Group, vec![page]);
    let shape = part(14, "Shape", AccessRole::Group, vec![]);
    let mut h = Harness::new();
    let window = part(1, "", AccessRole::Group, vec![pane, shape]);
    h.adapter.update(&window, None).expect("update");
    h.inbox();
    let said = [10, 11, 12, 14].map(|id| {
        let role = h.call(Harness::n(id), A, "GetRoleName", vec![]).body;
        role[0].as_str().unwrap_or_default().to_owned()
    });
    assert_eq!(said, ["landmark", "scroll pane", "article", "panel"]);
}

/// "Chats, button" did not say that Chats is the screen that is open.
#[test]
fn the_button_of_the_open_screen_says_that_it_is_the_current_one() {
    let mut h = Harness::new();
    let button = |id, on| {
        leaf(
            id,
            "Chats",
            Semantics::new(AccessRole::Button).selected(on),
            0.,
        )
    };
    let bar = LayoutNode::new(
        WidgetId::from_raw(1),
        "",
        WidgetRole::Container,
        Rect::new(0., 0., 80., 40.),
    )
    .with_children(vec![button(2, true), button(3, false)]);
    h.adapter.update(&bar, None).expect("update");
    h.inbox();
    let said = [2, 3].map(|id| {
        let words = h.call(Harness::n(id), A, "GetAttributes", vec![]).body;
        format!("{words:?}").contains("current")
    });
    assert_eq!(said, [true, false]);
}
