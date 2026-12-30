//! Linux accessibility: exposes the [`crate::accessibility`] tree on the AT-SPI2 bus.
//!
//! The adapter speaks D-Bus through the in-house [`super::atspi_bus`] client (no libdbus, no zbus).
//! It never blocks the UI loop after start-up: register [`AtspiAdapter::raw_fd`] with `poll`,
//! call [`AtspiAdapter::pump`] when it is readable, apply the returned actions, and call
//! [`AtspiAdapter::update`] with each fresh layout.
//!
//! Object model: the application root lives at `/org/a11y/atspi/accessible/root`, its only
//! child is the top-level window frame (`.../window`), whose child is the accessibility tree
//! root. Every other node is `/org/a11y/atspi/accessible/<WidgetId raw>`.
//!
//! Implemented interfaces: `Accessible`, `Application` (root), `Component`, `Action`, `Value`,
//! `Text`, `EditableText`, `Selection`, `Table`, `TableCell`, plus `org.freedesktop.DBus.Properties`, `Introspectable`
//! and `Peer`. Emitted events: `Object:StateChanged`, `PropertyChange`, `ChildrenChanged`,
//! `TextChanged`, `TextCaretMoved`, `TextSelectionChanged`, `Announcement`, and
//! `Window:Create/Activate/Deactivate`.
use super::atspi_bus::{
    Connection, Error, InterfaceInfo, Message, MessageType, MethodInfo, PropertyInfo,
    PropertySource, Result, Type, Value, errors, handle_peer, handle_properties, introspect_call,
    introspect_xml, session_bus_address,
};
use super::atspi_map::{
    is_current, node_actions, node_role, role, role_name, state, state_bits, state_name,
    state_words,
};
use crate::accessibility::shape::{TableShape, table_of};
use crate::accessibility::uia::{self, UiaError};
use crate::accessibility::words::{Piece, Words, spelled};
use crate::accessibility::{
    AccessAction, AccessActionKind, AccessRole, AccessValue, AccessibilityChange,
    AccessibilityNode, AccessibilityTree, LivePoliteness, NodeChange, diff_trees,
};
use crate::{LayoutNode, Point, Rect, WidgetId};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Path prefix of every exported object.
pub const PATH_PREFIX: &str = "/org/a11y/atspi/accessible/";
/// Path of the application root object.
pub const ROOT_PATH: &str = "/org/a11y/atspi/accessible/root";
const NULL_PATH: &str = "/org/a11y/atspi/null";
const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const APPLICATION: &str = "org.a11y.atspi.Application";
const COMPONENT: &str = "org.a11y.atspi.Component";
const ACTION: &str = "org.a11y.atspi.Action";
const VALUE: &str = "org.a11y.atspi.Value";
const TEXT: &str = "org.a11y.atspi.Text";
const EDITABLE_TEXT: &str = "org.a11y.atspi.EditableText";
const SELECTION: &str = "org.a11y.atspi.Selection";
const TABLE: &str = "org.a11y.atspi.Table";
const TABLE_CELL: &str = "org.a11y.atspi.TableCell";
const EVENT_OBJECT: &str = "org.a11y.atspi.Event.Object";
const EVENT_WINDOW: &str = "org.a11y.atspi.Event.Window";
const START_TIMEOUT: Duration = Duration::from_millis(400);

/// An exported object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Obj {
    /// The application.
    Root,
    /// The top-level window frame.
    Window,
    /// A tree node.
    Node(WidgetId),
}

impl Obj {
    /// Object path of this object.
    #[must_use]
    pub fn path(self) -> String {
        match self {
            Self::Root => ROOT_PATH.to_owned(),
            Self::Window => format!("{PATH_PREFIX}window"),
            Self::Node(id) => format!("{PATH_PREFIX}{}", id.raw()),
        }
    }

    /// Parses an object path produced by [`Obj::path`].
    #[must_use]
    pub fn from_path(path: &str) -> Option<Self> {
        match path.strip_prefix(PATH_PREFIX)? {
            "root" => Some(Self::Root),
            "window" => Some(Self::Window),
            n if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => {
                n.parse().ok().map(|r| Self::Node(WidgetId::from_raw(r)))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
struct Loc {
    parent: Obj,
    index: usize,
    path: Vec<usize>,
}

/// Everything needed to answer calls: the latest tree plus identity of this application.
#[derive(Debug)]
struct Model {
    bus_name: String,
    app_name: String,
    title: String,
    origin: Point,
    parent_ref: (String, String),
    tree: Option<AccessibilityTree>,
    locs: HashMap<WidgetId, Loc>,
    pending: Vec<(WidgetId, AccessAction)>,
    /// The field whose selection grows to the front, where its caret is.
    backwards: Option<WidgetId>,
    /// Whether the window has the keyboard.
    active: bool,
}

fn node_at<'a>(tree: &'a AccessibilityTree, path: &[usize]) -> Option<&'a AccessibilityNode> {
    let mut n = &tree.root;
    for i in path {
        n = n.children.get(*i)?;
    }
    Some(n)
}

fn index_tree(
    node: &AccessibilityNode,
    parent: Obj,
    index: usize,
    path: &mut Vec<usize>,
    out: &mut HashMap<WidgetId, Loc>,
) {
    out.insert(
        node.id,
        Loc {
            parent,
            index,
            path: path.clone(),
        },
    );
    for (i, c) in node.children.iter().enumerate() {
        path.push(i);
        index_tree(c, Obj::Node(node.id), i, path, out);
        path.pop();
    }
}

fn null_ref() -> Value {
    Value::object_ref("", NULL_PATH)
}

fn is_text_role(r: AccessRole) -> bool {
    matches!(
        r,
        AccessRole::TextBox | AccessRole::MultilineTextBox | AccessRole::SearchBox
    )
}

/// Whether the words of `n` can be read by the letter, word and line, not only as a whole.
fn has_text(n: &AccessibilityNode) -> bool {
    use AccessRole::{Heading, StaticText, Terminal};
    is_text_role(n.access_role)
        || n.text_selection.is_some()
        || matches!(n.access_role, Terminal | StaticText | Heading(_))
        || n.is_reading_text()
}

fn selectable_container(n: &AccessibilityNode) -> bool {
    matches!(
        n.access_role,
        AccessRole::TabList
            | AccessRole::ListBox
            | AccessRole::List
            | AccessRole::Tree
            | AccessRole::Menu
            | AccessRole::MenuBar
    ) && n.children.iter().any(|c| c.states.selected.is_some())
}

/// Text exposed through `Text`: the value text when present, else the name. A text field's
/// name is never its content, and a secret's content is never exported.
fn node_text(n: &AccessibilityNode) -> String {
    match &n.value {
        _ if n.states.protected => String::new(),
        Some(AccessValue::Text(t)) => t.clone(),
        _ if is_text_role(n.access_role) || n.access_role == AccessRole::ComboBox => String::new(),
        _ => n.label.clone(),
    }
}

/// D-Bus strings cannot hold U+0000, and remote text shown in a widget can.
fn scrub(node: &mut AccessibilityNode) {
    let clean = |text: &mut String| {
        if text.contains('\0') {
            *text = text.replace('\0', "\u{fffd}");
        }
    };
    clean(&mut node.label);
    if let Some(AccessValue::Text(t) | AccessValue::Number { text: Some(t), .. }) = &mut node.value
    {
        clean(t);
    }
    [
        &mut node.description,
        &mut node.shortcut,
        &mut node.placeholder,
        &mut node.identifier,
        &mut node.role_description,
    ]
    .into_iter()
    .flatten()
    .for_each(clean);
    node.children.iter_mut().for_each(scrub);
}

/// Runs `work` on its own thread, calling `wake` once its result is ready to be received.
fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> Option<T> + Send + 'static,
    wake: impl FnOnce() + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    // A failed spawn drops the sender, which the receiver sees as "no result".
    let _ = std::thread::Builder::new()
        .name("rusty-gui-atspi".into())
        .spawn(move || {
            if let Some(value) = work() {
                if tx.send(value).is_ok() {
                    wake();
                }
            }
        });
    rx
}

/// How often the desktop said that it wants accessibility, or no longer does.
static TOLD: AtomicU32 = AtomicU32::new(0);

/// A number that grows whenever the desktop turns accessibility on or off, as when a person starts
/// a screen reader. A window without an adapter tries [`AtspiAdapter::connect_in_background`]
/// again then. It stays the same until [`watch`] was called.
#[must_use]
pub fn told() -> u32 {
    TOLD.load(Ordering::Relaxed)
}

/// Listens for the rest of the program's life to whether the desktop wants accessibility, and
/// calls `wake` from another thread after [`told`] grew. Only the first call does something.
pub fn watch(wake: impl Fn() + Send + Sync + 'static) {
    static BUS: OnceLock<Option<super::dbus::Connection>> = OnceLock::new();
    if opted_out() || BUS.get().is_some() {
        return;
    }
    // A slow bus must not hold up the first window.
    let _ = std::thread::Builder::new()
        .name("rusty-gui-atspi".into())
        .spawn(move || {
            BUS.get_or_init(|| {
                let bus = super::dbus::Connection::session().ok()?;
                bus.on_signal(Arc::new(move |said| {
                    let of = said.body.first().and_then(super::dbus::Value::as_str);
                    if said.member.as_deref() == Some("PropertiesChanged")
                        && of == Some("org.a11y.Status")
                    {
                        TOLD.fetch_add(1, Ordering::Relaxed);
                        wake();
                    }
                }));
                let rule = "type='signal',path='/org/a11y/bus',\
                            interface='org.freedesktop.DBus.Properties',\
                            member='PropertiesChanged'";
                bus.add_match(rule).ok()?;
                Some(bus)
            });
        });
}

fn number_of(n: &AccessibilityNode) -> Option<(f64, f64, f64, f64)> {
    match n.value {
        Some(AccessValue::Number {
            now,
            min,
            max,
            step,
            ..
        }) => Some((now, min, max, step)),
        _ => None,
    }
}

/// Flat description of one object, used to answer calls.
struct Info<'a> {
    node: Option<&'a AccessibilityNode>,
    role: u32,
    name: String,
    description: String,
    parent: Obj,
    index: i32,
    children: Vec<Obj>,
    bounds: Rect,
    interfaces: Vec<&'static str>,
    states: u64,
}

impl Model {
    fn obj_ref(&self, o: Obj) -> Value {
        Value::object_ref(self.bus_name.clone(), o.path())
    }

    fn window_bounds(&self) -> Rect {
        self.tree
            .as_ref()
            .map_or(Rect::new(0., 0., 0., 0.), |t| t.root.bounds)
    }

    fn info(&self, obj: Obj) -> Option<Info<'_>> {
        match obj {
            Obj::Root => Some(Info {
                node: None,
                role: role::APPLICATION,
                name: self.app_name.clone(),
                description: String::new(),
                parent: Obj::Root,
                index: -1,
                children: vec![Obj::Window],
                bounds: self.window_bounds(),
                interfaces: vec![ACCESSIBLE, APPLICATION, COMPONENT],
                states: (1 << state::ENABLED)
                    | (1 << state::SENSITIVE)
                    | (1 << state::SHOWING)
                    | (1 << state::VISIBLE),
            }),
            Obj::Window => {
                let tree = self.tree.as_ref()?;
                Some(Info {
                    node: None,
                    role: role::FRAME,
                    name: self.title.clone(),
                    description: String::new(),
                    parent: Obj::Root,
                    index: 0,
                    children: vec![Obj::Node(tree.root.id)],
                    bounds: tree.root.bounds,
                    interfaces: vec![ACCESSIBLE, COMPONENT],
                    states: (1 << state::ENABLED)
                        | (1 << state::SENSITIVE)
                        | (1 << state::SHOWING)
                        | (1 << state::VISIBLE)
                        | (u64::from(self.active) << state::ACTIVE)
                        | (1 << state::OPAQUE)
                        | (1 << state::FOCUSABLE),
                })
            }
            Obj::Node(id) => {
                let tree = self.tree.as_ref()?;
                let loc = self.locs.get(&id)?;
                let node = node_at(tree, &loc.path)?;
                let above = loc.path.split_last().and_then(|(_, up)| node_at(tree, up));
                let mut interfaces = vec![ACCESSIBLE, COMPONENT];
                if !node_actions(node).is_empty() {
                    interfaces.push(ACTION);
                }
                if number_of(node).is_some() {
                    interfaces.push(VALUE);
                }
                if has_text(node) {
                    interfaces.push(TEXT);
                }
                if is_text_role(node.access_role) && !node.states.read_only {
                    interfaces.push(EDITABLE_TEXT);
                }
                if selectable_container(node) {
                    interfaces.push(SELECTION);
                }
                match node.access_role {
                    AccessRole::Table => interfaces.push(TABLE),
                    AccessRole::Cell | AccessRole::ColumnHeader
                        if table_of(&tree.root, id).is_some() =>
                    {
                        interfaces.push(TABLE_CELL);
                    }
                    _ => {}
                }
                let parent = if loc.parent == Obj::Root {
                    Obj::Window
                } else {
                    loc.parent
                };
                Some(Info {
                    node: Some(node),
                    role: node_role(node, above.map(|n| n.access_role)),
                    name: node.spoken_name().to_owned(),
                    description: node.description.clone().unwrap_or_default(),
                    parent: if id == tree.root.id {
                        Obj::Window
                    } else {
                        parent
                    },
                    index: loc.index as i32,
                    children: node.children.iter().map(|c| Obj::Node(c.id)).collect(),
                    bounds: node.bounds,
                    interfaces,
                    states: state_bits(node),
                })
            }
        }
    }

    fn extents(&self, info: &Info<'_>, coord: u32) -> (i32, i32, i32, i32) {
        // The bus counts in pixels. Elsewhere this file is only built for its tests.
        #[cfg(target_os = "linux")]
        let scale = super::x11_scale::scale();
        #[cfg(not(target_os = "linux"))]
        let scale = 1.;
        let pixels =
            |b: Rect| Rect::new(b.x * scale, b.y * scale, b.width * scale, b.height * scale);
        let b = pixels(info.bounds);
        let (mut x, mut y) = (b.x, b.y);
        match coord {
            0 => {
                x += self.origin.x;
                y += self.origin.y;
            }
            2 => {
                let pb = self
                    .info(info.parent)
                    .map_or(Rect::new(0., 0., 0., 0.), |p| pixels(p.bounds));
                x -= pb.x;
                y -= pb.y;
            }
            _ => {}
        }
        (
            x.round() as i32,
            y.round() as i32,
            b.width.round() as i32,
            b.height.round() as i32,
        )
    }

    fn contains(&self, info: &Info<'_>, x: i32, y: i32, coord: u32) -> bool {
        let (ex, ey, w, h) = self.extents(info, coord);
        x >= ex && y >= ey && x < ex + w && y < ey + h
    }

    fn hit_test(&self, obj: Obj, x: i32, y: i32, coord: u32) -> Option<Obj> {
        let info = self.info(obj)?;
        if !self.contains(&info, x, y, coord) {
            return None;
        }
        for c in info.children.iter().rev() {
            if let Some(hit) = self.hit_test(*c, x, y, coord) {
                return Some(hit);
            }
        }
        Some(obj)
    }

    /// The links between a control and its visible label, as `a(ua(so))`.
    fn relations(&self, node: Option<&AccessibilityNode>) -> Value {
        const LABEL_FOR: u32 = 1;
        const LABELLED_BY: u32 = 2;
        let target = Type::Struct(vec![Type::String, Type::ObjectPath]);
        let mut sets = Vec::new();
        let mut add = |kind, ids: Vec<WidgetId>| {
            if !ids.is_empty() {
                let refs = ids.into_iter().map(|id| self.obj_ref(Obj::Node(id)));
                let refs = Value::Array(target.clone(), refs.collect());
                sets.push(Value::Struct(vec![Value::UInt32(kind), refs]));
            }
        };
        if let (Some(node), Some(tree)) = (node, &self.tree) {
            let label = node.labelled_by.filter(|id| tree.find(*id).is_some());
            add(LABELLED_BY, label.into_iter().collect());
            let named = tree.iter().filter(|n| n.labelled_by == Some(node.id));
            add(LABEL_FOR, named.map(|n| n.id).collect());
        }
        let set = Type::Struct(vec![Type::UInt32, Type::Array(Box::new(target))]);
        Value::Array(set, sets)
    }

    fn attributes(&self, info: &Info<'_>) -> Value {
        let mut e = vec![(Value::string("toolkit"), Value::string("rusty-gui"))];
        if let Some(n) = info.node {
            if let AccessRole::Heading(level) = n.access_role {
                e.push((Value::string("level"), Value::string(level.to_string())));
            }
            // What is chosen in a list that is folded away is in no element of its own.
            if n.access_role == AccessRole::ComboBox && !node_text(n).is_empty() {
                e.push((Value::string("valuetext"), Value::string(node_text(n))));
            }
            let place = n.place.map(|(at, of)| [("posinset", at), ("setsize", of)]);
            let level = n.level.map(|level| ("level", level));
            for (key, value) in place.into_iter().flatten().chain(level) {
                e.push((Value::string(key), Value::string(value.to_string())));
            }
            if is_current(n) {
                e.push((Value::string("current"), Value::string("true")));
            }
            if let Some(s) = &n.shortcut {
                e.push((Value::string("keyshortcuts"), Value::string(s.clone())));
            }
            if n.live != LivePoliteness::Off {
                let live = if n.live == LivePoliteness::Assertive {
                    "assertive"
                } else {
                    "polite"
                };
                e.push((Value::string("live"), Value::string(live)));
            }
        }
        Value::dict(Type::String, Type::String, e)
    }

    // --- property tables ----------------------------------------------------------------

    fn prop(&self, obj: Obj, interface: &str, name: &str) -> Option<Value> {
        let info = self.info(obj)?;
        if !info.interfaces.contains(&interface_static(interface)?) {
            return None;
        }
        let node = info.node;
        Some(match (interface, name) {
            (ACCESSIBLE, "Name") => Value::string(info.name.clone()),
            (ACCESSIBLE, "Description") => Value::string(info.description.clone()),
            (ACCESSIBLE, "Parent") => {
                if obj == Obj::Root {
                    Value::object_ref(self.parent_ref.0.clone(), self.parent_ref.1.clone())
                } else {
                    self.obj_ref(info.parent)
                }
            }
            (ACCESSIBLE, "ChildCount") => Value::Int32(info.children.len() as i32),
            (ACCESSIBLE, "Locale") => Value::string("C"),
            (ACCESSIBLE, "AccessibleId") => Value::string(match obj {
                Obj::Node(id) => id.raw().to_string(),
                _ => String::new(),
            }),
            (APPLICATION, "Id") => Value::Int32(0),
            (APPLICATION, "ToolkitName") => Value::string("rusty-gui"),
            (APPLICATION, "Version") => Value::string(env!("CARGO_PKG_VERSION")),
            (APPLICATION, "AtspiVersion") => Value::string("2.1"),
            (ACTION, "NActions") => Value::Int32(node_actions(node?).len() as i32),
            (VALUE, _) => {
                let (now, min, max, step) = number_of(node?)?;
                match name {
                    "MinimumValue" => Value::Double(min),
                    "MaximumValue" => Value::Double(max),
                    "CurrentValue" => Value::Double(now),
                    "MinimumIncrement" => {
                        Value::Double(if step > 0. { step } else { (max - min) / 100. })
                    }
                    "Text" => Value::string(
                        node?
                            .value
                            .as_ref()
                            .map(AccessValue::display)
                            .unwrap_or_default(),
                    ),
                    _ => return None,
                }
            }
            (TEXT, "CharacterCount") => Value::Int32(node_text(node?).chars().count() as i32),
            (TEXT, "CaretOffset") => Value::Int32(self.words(node?).caret as i32),
            (TABLE, _) => {
                let shape = TableShape::of(node?);
                let chosen = shape.lines().filter(|line| line_chosen(line)).count();
                match name {
                    "NRows" => Value::Int32(shape.lines().count() as i32),
                    "NColumns" => Value::Int32(shape.columns() as i32),
                    "NSelectedRows" => Value::Int32(chosen as i32),
                    "NSelectedColumns" => Value::Int32(0),
                    "Caption" | "Summary" => null_ref(),
                    _ => return None,
                }
            }
            (TABLE_CELL, _) => {
                let node = node?;
                let table = table_of(&self.tree.as_ref()?.root, node.id)?;
                match name {
                    "ColumnSpan" | "RowSpan" => Value::Int32(1),
                    "Position" => {
                        let (row, column) = TableShape::of(table).place(node.id)?;
                        Value::Struct(vec![Value::Int32(row as i32), Value::Int32(column as i32)])
                    }
                    "Table" => self.obj_ref(Obj::Node(table.id)),
                    _ => return None,
                }
            }
            (SELECTION, "NSelectedChildren") => Value::Int32(
                node?
                    .children
                    .iter()
                    .filter(|c| c.states.selected == Some(true))
                    .count() as i32,
            ),
            _ => return None,
        })
    }

    fn prop_names(interface: &str) -> &'static [&'static str] {
        match interface {
            ACCESSIBLE => &[
                "Name",
                "Description",
                "Parent",
                "ChildCount",
                "Locale",
                "AccessibleId",
            ],
            APPLICATION => &["Id", "ToolkitName", "Version", "AtspiVersion"],
            ACTION => &["NActions"],
            VALUE => &[
                "MinimumValue",
                "MaximumValue",
                "CurrentValue",
                "MinimumIncrement",
                "Text",
            ],
            TEXT => &["CharacterCount", "CaretOffset"],
            SELECTION => &["NSelectedChildren"],
            TABLE => &[
                "NRows",
                "NColumns",
                "Caption",
                "Summary",
                "NSelectedRows",
                "NSelectedColumns",
            ],
            TABLE_CELL => &["ColumnSpan", "Position", "RowSpan", "Table"],
            _ => &[],
        }
    }

    // --- method dispatch -----------------------------------------------------------------

    fn call(&self, msg: &Message, obj: Obj, queued: &mut Vec<(WidgetId, AccessAction)>) -> Message {
        let iface = msg.interface.as_deref().unwrap_or_default().to_owned();
        let member = msg.member.as_deref().unwrap_or_default().to_owned();
        let args = &msg.body;
        let ok = |body: Vec<Value>| Message::method_return(msg, body);
        let fail = |name: &str, text: &str| Message::error(msg, name, text);
        let int = |i: usize| args.get(i).and_then(Value::as_i32);
        let uint = |i: usize| args.get(i).and_then(Value::as_u32).unwrap_or(0);
        let Some(info) = self.info(obj) else {
            return fail(errors::UNKNOWN_OBJECT, "no such accessible");
        };
        if !info
            .interfaces
            .contains(&interface_static(&iface).unwrap_or(""))
        {
            return fail(errors::UNKNOWN_INTERFACE, &iface);
        }
        let node = info.node;
        match (iface.as_str(), member.as_str()) {
            (ACCESSIBLE, "GetChildAtIndex") => match int(0)
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| info.children.get(i))
            {
                Some(c) => ok(vec![self.obj_ref(*c)]),
                None => fail(errors::INVALID_ARGS, "child index out of range"),
            },
            (ACCESSIBLE, "GetChildren") => ok(vec![Value::Array(
                Type::Struct(vec![Type::String, Type::ObjectPath]),
                info.children.iter().map(|c| self.obj_ref(*c)).collect(),
            )]),
            (ACCESSIBLE, "GetIndexInParent") => ok(vec![Value::Int32(info.index)]),
            (ACCESSIBLE, "GetRole") => ok(vec![Value::UInt32(info.role)]),
            (ACCESSIBLE, "GetRoleName" | "GetLocalizedRoleName") => {
                ok(vec![Value::string(role_name(info.role))])
            }
            (ACCESSIBLE, "GetState") => ok(vec![Value::Array(
                Type::UInt32,
                state_words(info.states)
                    .iter()
                    .map(|w| Value::UInt32(*w))
                    .collect(),
            )]),
            (ACCESSIBLE, "GetAttributes") => ok(vec![self.attributes(&info)]),
            (ACCESSIBLE, "GetInterfaces") => {
                ok(vec![Value::string_array(info.interfaces.iter().copied())])
            }
            (ACCESSIBLE, "GetApplication") => ok(vec![self.obj_ref(Obj::Root)]),
            (ACCESSIBLE, "GetRelationSet") => ok(vec![self.relations(node)]),
            (APPLICATION, "GetLocale") => ok(vec![Value::string("C")]),
            (APPLICATION, "GetApplicationBusAddress") => ok(vec![Value::string("")]),
            (COMPONENT, "Contains") => {
                let hit = self.contains(&info, int(0).unwrap_or(0), int(1).unwrap_or(0), uint(2));
                ok(vec![Value::Bool(hit)])
            }
            (COMPONENT, "GetAccessibleAtPoint") => {
                let hit = self.hit_test(obj, int(0).unwrap_or(0), int(1).unwrap_or(0), uint(2));
                ok(vec![hit.map_or_else(null_ref, |o| self.obj_ref(o))])
            }
            (COMPONENT, "GetExtents") => {
                let (x, y, w, h) = self.extents(&info, uint(0));
                ok(vec![Value::Struct(vec![
                    Value::Int32(x),
                    Value::Int32(y),
                    Value::Int32(w),
                    Value::Int32(h),
                ])])
            }
            (COMPONENT, "GetPosition") => {
                let (x, y, _, _) = self.extents(&info, uint(0));
                ok(vec![Value::Int32(x), Value::Int32(y)])
            }
            (COMPONENT, "GetSize") => {
                let (_, _, w, h) = self.extents(&info, 1);
                ok(vec![Value::Int32(w), Value::Int32(h)])
            }
            (COMPONENT, "GetLayer") => ok(vec![Value::UInt32(if matches!(obj, Obj::Node(_)) {
                3
            } else {
                7
            })]),
            (COMPONENT, "GetMDIZOrder") => ok(vec![Value::Int16(0)]),
            (COMPONENT, "GetAlpha") => ok(vec![Value::Double(1.0)]),
            (COMPONENT, "GrabFocus") => match (obj, node) {
                (Obj::Node(id), Some(n))
                    if n.supports(AccessActionKind::Focus) && !n.states.disabled =>
                {
                    queued.push((id, AccessAction::Focus));
                    ok(vec![Value::Bool(true)])
                }
                _ => ok(vec![Value::Bool(false)]),
            },
            (COMPONENT, "ScrollTo") => match (obj, node) {
                (Obj::Node(id), Some(n)) if n.can_be_shown() => {
                    queued.push((id, AccessAction::ScrollIntoView));
                    ok(vec![Value::Bool(true)])
                }
                _ => ok(vec![Value::Bool(false)]),
            },
            (COMPONENT, "SetExtents" | "SetPosition" | "SetSize") => ok(vec![Value::Bool(false)]),
            (ACTION, _) => self.action_call(msg, obj, node, &member, queued),
            (VALUE, _) => fail(errors::UNKNOWN_METHOD, &member),
            (TEXT, _) => self.text_call(msg, &info, &member, queued),
            (EDITABLE_TEXT, "SetTextContents") => match (obj, args.first().and_then(Value::as_str))
            {
                (Obj::Node(id), Some(t)) => {
                    let action = node.and_then(|n| uia::value_set_action(n, t).ok());
                    let accepted = action.is_some();
                    queued.extend(action.map(|a| (id, a)));
                    ok(vec![Value::Bool(accepted)])
                }
                _ => fail(errors::INVALID_ARGS, "expected text"),
            },
            (EDITABLE_TEXT, "InsertText") => {
                let (Obj::Node(id), Some(pos), Some(t)) =
                    (obj, int(0), args.get(1).and_then(Value::as_str))
                else {
                    return fail(errors::INVALID_ARGS, "expected (position, text, length)");
                };
                // A secret cannot be read back, so it cannot be edited in part.
                let Some(n) = node.filter(|n| !n.states.protected) else {
                    return ok(vec![Value::Bool(false)]);
                };
                let mut chars: Vec<char> = node_text(n).chars().collect();
                let at = pos.clamp(0, chars.len() as i32) as usize;
                let tail = chars.split_off(at);
                chars.extend(t.chars());
                chars.extend(tail);
                let text: String = chars.into_iter().collect();
                let action = uia::value_set_action(n, &text).ok();
                let accepted = action.is_some();
                queued.extend(action.map(|a| (id, a)));
                ok(vec![Value::Bool(accepted)])
            }
            (EDITABLE_TEXT, "DeleteText") => {
                let (Obj::Node(id), Some(s), Some(e)) = (obj, int(0), int(1)) else {
                    return fail(errors::INVALID_ARGS, "expected (start, end)");
                };
                let Some(n) = node.filter(|n| !n.states.protected) else {
                    return ok(vec![Value::Bool(false)]);
                };
                let mut chars: Vec<char> = node_text(n).chars().collect();
                let (s, e) = (
                    s.clamp(0, chars.len() as i32) as usize,
                    e.clamp(0, chars.len() as i32) as usize,
                );
                let mut accepted = false;
                if s < e {
                    chars.drain(s..e);
                    let text: String = chars.into_iter().collect();
                    let action = uia::value_set_action(n, &text).ok();
                    accepted = action.is_some();
                    queued.extend(action.map(|a| (id, a)));
                }
                ok(vec![Value::Bool(accepted)])
            }
            (EDITABLE_TEXT, "CopyText" | "CutText" | "PasteText") => ok(vec![Value::Bool(false)]),
            (SELECTION, _) => self.selection_call(msg, node, &member, queued),
            (TABLE, _) => self.table_call(msg, node, &member, queued),
            (TABLE_CELL, "GetColumnHeaderCells" | "GetRowHeaderCells") => {
                let table = node
                    .zip(self.tree.as_ref())
                    .and_then(|(n, tree)| Some((n.id, table_of(&tree.root, n.id)?)));
                let head = table.and_then(|(id, table)| {
                    let shape = TableShape::of(table);
                    let (_, column) = shape.place(id)?;
                    shape
                        .headers
                        .get(column)
                        .filter(|h| h.id != id)
                        .map(|h| h.id)
                });
                let head = head.filter(|_| member == "GetColumnHeaderCells");
                ok(vec![Value::Array(
                    Type::Struct(vec![Type::String, Type::ObjectPath]),
                    head.map(|id| self.obj_ref(Obj::Node(id)))
                        .into_iter()
                        .collect(),
                )])
            }
            (TABLE_CELL, "GetRowColumnSpan") => {
                let place = node
                    .zip(self.tree.as_ref())
                    .and_then(|(n, tree)| TableShape::of(table_of(&tree.root, n.id)?).place(n.id));
                let (row, column) = place.unwrap_or_default();
                let numbers = [row as i32, column as i32, 1, 1].map(Value::Int32);
                let mut body = vec![Value::Bool(place.is_some())];
                body.extend(numbers);
                ok(body)
            }
            _ => fail(errors::UNKNOWN_METHOD, &member),
        }
    }

    fn words(&self, node: &AccessibilityNode) -> Words {
        let backwards = self.backwards == Some(node.id);
        Words::new(&node_text(node), node.text_selection.clone(), backwards)
    }

    fn text_call(
        &self,
        msg: &Message,
        info: &Info<'_>,
        member: &str,
        queued: &mut Vec<(WidgetId, AccessAction)>,
    ) -> Message {
        let Some(node) = info.node else {
            return Message::error(msg, errors::UNKNOWN_METHOD, member);
        };
        let ok = |body: Vec<Value>| Message::method_return(msg, body);
        let int = |i: usize| msg.body.get(i).and_then(Value::as_i32).unwrap_or(0);
        let uint = |i: usize| msg.body.get(i).and_then(Value::as_u32).unwrap_or(0);
        let words = self.words(node);
        let len = words.chars.len();
        let place = |i: usize| usize::try_from(int(i)).unwrap_or(0).min(len);
        let piece = |found: std::ops::Range<usize>| {
            ok(vec![
                Value::string(words.chars[found.clone()].iter().collect::<String>()),
                Value::Int32(found.start as i32),
                Value::Int32(found.end as i32),
            ])
        };
        let mut select = |range: std::ops::Range<usize>| {
            let can = node.supports(AccessActionKind::SetTextSelection) && !node.states.disabled;
            if can {
                let bytes = words.byte(range.start)..words.byte(range.end);
                queued.push((node.id, AccessAction::SetTextSelection(bytes)));
            }
            ok(vec![Value::Bool(can)])
        };
        let selected = !words.selection.is_empty();
        let plain = || Value::dict(Type::String, Type::String, vec![]);
        // Lines share the height of the text. For a terminal and for text that does not wrap this
        // is where they are.
        let span = |from: usize, to: usize| {
            let ((first, lines), (last, _)) = (words.line(from), words.line(to));
            let (x, y, w, h) =
                self.extents(info, uint(if member == "GetRangeExtents" { 2 } else { 1 }));
            let each = f64::from(h) / lines as f64;
            let top = f64::from(y) + each * first as f64;
            ok([
                f64::from(x),
                top,
                f64::from(w),
                each * (last - first + 1) as f64,
            ]
            .map(|v| Value::Int32(v.round() as i32))
            .to_vec())
        };
        match member {
            "GetText" => ok(vec![Value::string(words.part(int(0), int(1)))]),
            "GetStringAtOffset" => match Piece::from_granularity(uint(1)) {
                Some(kind) => piece(words.around(place(0), kind)),
                None => Message::error(msg, errors::INVALID_ARGS, "unknown granularity"),
            },
            "GetTextAtOffset" | "GetTextBeforeOffset" | "GetTextAfterOffset" => {
                match (Piece::from_boundary(uint(1)), member) {
                    (None, _) => Message::error(msg, errors::INVALID_ARGS, "unknown boundary"),
                    (Some(kind), "GetTextAtOffset") => piece(words.around(place(0), kind)),
                    (Some(kind), _) => {
                        piece(words.beside(place(0), kind, member == "GetTextAfterOffset"))
                    }
                }
            }
            "GetCharacterAtOffset" => {
                let c = usize::try_from(int(0))
                    .ok()
                    .and_then(|i| words.chars.get(i));
                ok(vec![Value::Int32(c.map_or(0, |c| *c as i32))])
            }
            "GetCharacterCount" => ok(vec![Value::Int32(len as i32)]),
            "GetCaretOffset" => ok(vec![Value::Int32(words.caret as i32)]),
            "SetCaretOffset" => select(place(0)..place(0)),
            "GetNSelections" => ok(vec![Value::Int32(i32::from(selected))]),
            "GetSelection" => {
                let range = if selected && int(0) == 0 {
                    words.selection.clone()
                } else {
                    0..0
                };
                ok(vec![
                    Value::Int32(range.start as i32),
                    Value::Int32(range.end as i32),
                ])
            }
            "AddSelection" => select(place(0).min(place(1))..place(0).max(place(1))),
            "SetSelection" => select(place(1).min(place(2))..place(1).max(place(2))),
            "RemoveSelection" => select(words.caret..words.caret),
            "GetCharacterExtents" => span(place(0), place(0)),
            "GetRangeExtents" => {
                let (from, to) = (place(0), place(1).max(place(0)));
                // The line break at the end of a line does not reach into the next one.
                span(from, to.saturating_sub(1).max(from))
            }
            "GetOffsetAtPoint" => {
                let (_, y, _, h) = self.extents(info, uint(2));
                let lines = words.line(len).1;
                let line = f64::from(int(1) - y) / f64::from(h.max(1)) * lines as f64;
                let line = (line.max(0.) as usize).min(lines - 1);
                let start = words.chars.iter().enumerate().filter(|(_, c)| **c == '\n');
                let start = line
                    .checked_sub(1)
                    .and_then(|n| start.map(|(i, _)| i + 1).nth(n));
                ok(vec![Value::Int32(start.unwrap_or(0) as i32)])
            }
            "GetAttributes" | "GetAttributeRun" => {
                let at = usize::try_from(int(0)).unwrap_or(0);
                let (part, wrong) = spelled(&node_text(node), &node.misspelled, at);
                let told = wrong.then(|| (Value::string("invalid"), Value::string("spelling")));
                let told = Value::dict(Type::String, Type::String, told.into_iter().collect());
                let (start, end) = (part.start as i32, part.end as i32);
                ok(vec![told, Value::Int32(start), Value::Int32(end)])
            }
            "GetDefaultAttributes" | "GetDefaultAttributeSet" => ok(vec![plain()]),
            "ScrollSubstringTo" => {
                let can = node.can_be_shown();
                queued.extend(can.then_some((node.id, AccessAction::ScrollIntoView)));
                ok(vec![Value::Bool(can)])
            }
            _ => Message::error(msg, errors::UNKNOWN_METHOD, member),
        }
    }

    fn action_call(
        &self,
        msg: &Message,
        obj: Obj,
        node: Option<&AccessibilityNode>,
        member: &str,
        queued: &mut Vec<(WidgetId, AccessAction)>,
    ) -> Message {
        let acts = node.map(node_actions).unwrap_or_default();
        let index = msg
            .body
            .first()
            .and_then(Value::as_i32)
            .and_then(|i| usize::try_from(i).ok());
        let at = index.and_then(|i| acts.get(i)).copied();
        let ok = |body: Vec<Value>| Message::method_return(msg, body);
        match member {
            "GetNActions" => ok(vec![Value::Int32(acts.len() as i32)]),
            "GetName" | "GetLocalizedName" => ok(vec![Value::string(at.map_or("", |a| a.0))]),
            "GetDescription" => ok(vec![Value::string("")]),
            "GetKeyBinding" => ok(vec![Value::string(
                node.and_then(|n| n.shortcut.clone())
                    .filter(|_| index == Some(0))
                    .unwrap_or_default(),
            )]),
            "GetActions" => ok(vec![Value::Array(
                Type::Struct(vec![Type::String, Type::String, Type::String]),
                acts.iter()
                    .map(|a| {
                        Value::Struct(vec![
                            Value::string(a.0),
                            Value::string(""),
                            Value::string(""),
                        ])
                    })
                    .collect(),
            )]),
            "DoAction" => match (obj, at) {
                (Obj::Node(id), Some((_, kind))) => {
                    let action = match kind {
                        AccessActionKind::Increment => AccessAction::Increment,
                        AccessActionKind::Decrement => AccessAction::Decrement,
                        AccessActionKind::Expand => AccessAction::Expand,
                        AccessActionKind::Collapse => AccessAction::Collapse,
                        AccessActionKind::ShowMenu => AccessAction::ShowMenu,
                        _ => AccessAction::Press,
                    };
                    queued.push((id, action));
                    ok(vec![Value::Bool(true)])
                }
                _ => ok(vec![Value::Bool(false)]),
            },
            _ => Message::error(msg, errors::UNKNOWN_METHOD, member),
        }
    }

    /// The rows and columns in view. The names of the columns are the first row.
    fn table_call(
        &self,
        msg: &Message,
        node: Option<&AccessibilityNode>,
        member: &str,
        queued: &mut Vec<(WidgetId, AccessAction)>,
    ) -> Message {
        let Some(table) = node else {
            return Message::error(msg, errors::UNKNOWN_METHOD, member);
        };
        let shape = TableShape::of(table);
        let columns = shape.columns().max(1);
        let int = |i: usize| msg.body.get(i).and_then(Value::as_i32).unwrap_or(-1);
        let at = |i: usize| usize::try_from(int(i)).ok();
        let ok = |body: Vec<Value>| Message::method_return(msg, body);
        let number = |n: Option<usize>| ok(vec![Value::Int32(n.map_or(-1, |n| n as i32))]);
        let cell = |row: Option<usize>, column: Option<usize>| {
            shape.lines().nth(row?)?.get(column?).copied()
        };
        let object = |found: Option<&AccessibilityNode>| {
            ok(vec![
                found.map_or_else(null_ref, |n| self.obj_ref(Obj::Node(n.id))),
            ])
        };
        let row_chosen = |row: Option<usize>| {
            row.and_then(|r| shape.lines().nth(r))
                .is_some_and(line_chosen)
        };
        match member {
            "GetAccessibleAt" => object(cell(at(0), at(1))),
            "GetIndexAt" => {
                let found = cell(at(0), at(1)).and(at(0).zip(at(1)));
                number(found.map(|(row, column)| row * columns + column))
            }
            "GetRowAtIndex" => number(at(0).map(|i| i / columns)),
            "GetColumnAtIndex" => number(at(0).map(|i| i % columns)),
            "GetRowExtentAt" | "GetColumnExtentAt" => number(Some(1)),
            "GetColumnHeader" => object(at(0).and_then(|c| shape.headers.get(c)).copied()),
            "GetRowHeader" => object(None),
            "GetColumnDescription" => {
                let head = at(0).and_then(|c| shape.headers.get(c));
                ok(vec![Value::string(head.map_or("", |h| h.label.as_str()))])
            }
            "GetRowDescription" => ok(vec![Value::string("")]),
            "GetSelectedRows" | "GetSelectedColumns" => {
                let rows = shape
                    .lines()
                    .enumerate()
                    .filter(|(_, line)| line_chosen(line));
                let rows = rows.map(|(i, _)| Value::Int32(i as i32));
                let rows = rows.filter(|_| member == "GetSelectedRows").collect();
                ok(vec![Value::Array(Type::Int32, rows)])
            }
            "IsRowSelected" | "IsSelected" => ok(vec![Value::Bool(row_chosen(at(0)))]),
            "IsColumnSelected" => ok(vec![Value::Bool(false)]),
            "AddRowSelection" => {
                let row = at(0).and_then(|r| {
                    shape
                        .rows
                        .get(r.checked_sub(shape.lines().count() - shape.rows.len())?)
                });
                let row = row.filter(|(row, _)| row.supports(AccessActionKind::Press));
                queued.extend(row.map(|(row, _)| (row.id, AccessAction::Press)));
                ok(vec![Value::Bool(row.is_some())])
            }
            "AddColumnSelection" | "RemoveRowSelection" | "RemoveColumnSelection" => {
                ok(vec![Value::Bool(false)])
            }
            "GetRowColumnExtentsAtIndex" => {
                let (row, column) = at(0).map_or((0, 0), |i| (i / columns, i % columns));
                let found = cell(Some(row), Some(column)).is_some();
                ok(vec![
                    Value::Bool(found),
                    Value::Int32(row as i32),
                    Value::Int32(column as i32),
                    Value::Int32(1),
                    Value::Int32(1),
                    Value::Bool(row_chosen(Some(row))),
                ])
            }
            _ => Message::error(msg, errors::UNKNOWN_METHOD, member),
        }
    }

    fn selection_call(
        &self,
        msg: &Message,
        node: Option<&AccessibilityNode>,
        member: &str,
        queued: &mut Vec<(WidgetId, AccessAction)>,
    ) -> Message {
        let Some(n) = node else {
            return Message::error(msg, errors::UNKNOWN_METHOD, member);
        };
        let index = msg
            .body
            .first()
            .and_then(Value::as_i32)
            .and_then(|i| usize::try_from(i).ok());
        let selected: Vec<&AccessibilityNode> = n
            .children
            .iter()
            .filter(|c| c.states.selected == Some(true))
            .collect();
        let ok = |body: Vec<Value>| Message::method_return(msg, body);
        match member {
            "GetNSelectedChildren" => ok(vec![Value::Int32(selected.len() as i32)]),
            "GetSelectedChild" => match index.and_then(|i| selected.get(i)) {
                Some(c) => ok(vec![self.obj_ref(Obj::Node(c.id))]),
                None => Message::error(msg, errors::INVALID_ARGS, "no such selected child"),
            },
            "IsChildSelected" => ok(vec![Value::Bool(
                index
                    .and_then(|i| n.children.get(i))
                    .is_some_and(|c| c.states.selected == Some(true)),
            )]),
            "SelectChild" => match index.and_then(|i| n.children.get(i)) {
                Some(c) if !c.states.disabled => {
                    queued.push((c.id, AccessAction::Press));
                    ok(vec![Value::Bool(true)])
                }
                _ => ok(vec![Value::Bool(false)]),
            },
            "DeselectChild" | "DeselectSelectedChild" | "SelectAll" | "ClearSelection" => {
                ok(vec![Value::Bool(false)])
            }
            _ => Message::error(msg, errors::UNKNOWN_METHOD, member),
        }
    }
}

/// The field in which the selection was last pulled to the front, so its caret is there.
fn grown_to_the_front(
    old: &AccessibilityTree,
    new: &AccessibilityTree,
    before: Option<WidgetId>,
) -> Option<WidgetId> {
    let node = new.focused()?;
    let now = node.text_selection.clone().filter(|s| !s.is_empty())?;
    let was = old.find(node.id)?.text_selection.clone()?;
    let front = if was == now {
        before == Some(node.id)
    } else {
        now.end == was.end && now.start != was.start
    };
    front.then_some(node.id)
}

/// Whether the row that `line` holds the cells of is chosen.
fn line_chosen(line: &[&AccessibilityNode]) -> bool {
    line.iter().any(|cell| cell.states.selected == Some(true))
}

fn interface_static(name: &str) -> Option<&'static str> {
    [
        ACCESSIBLE,
        APPLICATION,
        COMPONENT,
        ACTION,
        VALUE,
        TEXT,
        EDITABLE_TEXT,
        SELECTION,
        TABLE,
        TABLE_CELL,
    ]
    .into_iter()
    .find(|i| *i == name)
}

struct Props<'a>(&'a mut Model);

impl PropertySource for Props<'_> {
    fn get_property(&self, path: &str, interface: &str, name: &str) -> Option<Value> {
        self.0.prop(Obj::from_path(path)?, interface, name)
    }
    fn all_properties(&self, path: &str, interface: &str) -> Option<Vec<(String, Value)>> {
        let obj = Obj::from_path(path)?;
        let info = self.0.info(obj)?;
        if !info.interfaces.contains(&interface_static(interface)?) {
            return None;
        }
        Some(
            Model::prop_names(interface)
                .iter()
                .filter_map(|n| self.0.prop(obj, interface, n).map(|v| ((*n).to_owned(), v)))
                .collect(),
        )
    }
    fn set_property(
        &mut self,
        path: &str,
        interface: &str,
        name: &str,
        value: &Value,
    ) -> std::result::Result<(), &'static str> {
        let Some(Obj::Node(id)) = Obj::from_path(path) else {
            return Err(errors::UNKNOWN_OBJECT);
        };
        match (interface, name) {
            (VALUE, "CurrentValue") => {
                let v = value.as_f64().ok_or(errors::INVALID_ARGS)?;
                let node = self.0.tree.as_ref().and_then(|t| t.find(id));
                let node = node.ok_or(errors::UNKNOWN_OBJECT)?;
                let action = uia::range_set_action(node, v).map_err(|e| match e {
                    UiaError::InvalidArg => errors::INVALID_ARGS,
                    _ => errors::PROPERTY_READ_ONLY,
                })?;
                self.0.pending.push((id, action));
                Ok(())
            }
            _ => Err(errors::PROPERTY_READ_ONLY),
        }
    }
}

fn interface_infos() -> Vec<InterfaceInfo> {
    let m = |name: &'static str| MethodInfo { name, args: vec![] };
    let iface =
        |name: &'static str, methods: &[&'static str], props: &[&'static str]| InterfaceInfo {
            name,
            methods: methods.iter().map(|n| m(n)).collect(),
            signals: vec![],
            properties: props
                .iter()
                .map(|p| PropertyInfo {
                    name: p,
                    signature: "v",
                    access: "read",
                })
                .collect(),
        };
    vec![
        iface(
            ACCESSIBLE,
            &[
                "GetChildAtIndex",
                "GetChildren",
                "GetIndexInParent",
                "GetRole",
                "GetRoleName",
                "GetState",
                "GetAttributes",
                "GetInterfaces",
                "GetApplication",
            ],
            Model::prop_names(ACCESSIBLE),
        ),
        iface(
            COMPONENT,
            &[
                "Contains",
                "GetAccessibleAtPoint",
                "GetExtents",
                "GrabFocus",
                "ScrollTo",
            ],
            &[],
        ),
        iface(
            ACTION,
            &["GetName", "DoAction", "GetActions"],
            &["NActions"],
        ),
        iface(VALUE, &[], Model::prop_names(VALUE)),
        iface(
            TEXT,
            &[
                "GetText",
                "GetStringAtOffset",
                "GetTextAtOffset",
                "GetTextBeforeOffset",
                "GetTextAfterOffset",
                "GetCharacterAtOffset",
                "SetCaretOffset",
                "GetNSelections",
                "GetSelection",
                "AddSelection",
                "SetSelection",
                "RemoveSelection",
                "GetCharacterExtents",
                "GetRangeExtents",
                "GetOffsetAtPoint",
                "GetAttributes",
                "GetAttributeRun",
                "GetDefaultAttributes",
                "GetDefaultAttributeSet",
                "ScrollSubstringTo",
            ],
            Model::prop_names(TEXT),
        ),
        iface(
            EDITABLE_TEXT,
            &["SetTextContents", "InsertText", "DeleteText"],
            &[],
        ),
        iface(
            SELECTION,
            &["GetSelectedChild", "SelectChild", "IsChildSelected"],
            &["NSelectedChildren"],
        ),
        iface(
            TABLE,
            &[
                "GetAccessibleAt",
                "GetIndexAt",
                "GetRowAtIndex",
                "GetColumnAtIndex",
                "GetColumnHeader",
                "GetColumnDescription",
                "GetSelectedRows",
                "IsRowSelected",
                "AddRowSelection",
                "GetRowColumnExtentsAtIndex",
            ],
            Model::prop_names(TABLE),
        ),
        iface(
            TABLE_CELL,
            &[
                "GetColumnHeaderCells",
                "GetRowHeaderCells",
                "GetRowColumnSpan",
            ],
            Model::prop_names(TABLE_CELL),
        ),
    ]
}

/// Exports an accessibility tree on the AT-SPI bus.
#[derive(Debug)]
pub struct AtspiAdapter {
    conn: Connection,
    model: Model,
    outbox: Vec<Message>,
    embed_serial: Option<u32>,
}

/// `true` when the environment opts out of AT-SPI (`RUSTY_GUI_A11Y=0|off|false|no`).
#[must_use]
pub fn opted_out() -> bool {
    std::env::var("RUSTY_GUI_A11Y")
        .map(|v| {
            matches!(
                v.to_ascii_lowercase().as_str(),
                "0" | "off" | "false" | "no"
            )
        })
        .unwrap_or(false)
}

fn forced_on() -> bool {
    std::env::var("RUSTY_GUI_A11Y")
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
        .unwrap_or(false)
}

/// Finds and connects to the accessibility bus. `Ok(None)` means accessibility is not wanted
/// (no session bus, not enabled); errors mean it was wanted but unreachable. Blocks for at
/// most a few hundred milliseconds.
pub fn connect_a11y_bus() -> Result<Option<Connection>> {
    let Some(session) = session_bus_address() else {
        return Ok(None);
    };
    let mut bus = Connection::connect(&session, START_TIMEOUT)?;
    bus.hello(START_TIMEOUT)?;
    if !forced_on() {
        let get = Message::method_call(
            Some("org.a11y.Bus"),
            "/org/a11y/bus",
            Some("org.freedesktop.DBus.Properties"),
            "Get",
        )
        .with_body(vec![
            Value::string("org.a11y.Status"),
            Value::string("IsEnabled"),
        ]);
        let enabled = match bus.call_blocking(get, START_TIMEOUT) {
            Ok(body) => body
                .first()
                .map(Value::unwrap_variant)
                .and_then(Value::as_bool)
                .unwrap_or(false),
            Err(Error::Remote { .. }) => false,
            Err(e) => return Err(e),
        };
        if !enabled {
            return Ok(None);
        }
    }
    let call = Message::method_call(
        Some("org.a11y.Bus"),
        "/org/a11y/bus",
        Some("org.a11y.Bus"),
        "GetAddress",
    );
    let body = bus.call_blocking(call, START_TIMEOUT)?;
    let Some(addr) = body.first().and_then(Value::as_str) else {
        return Err(Error::Protocol("GetAddress returned no address".into()));
    };
    let mut a11y = Connection::connect(addr, START_TIMEOUT)?;
    a11y.hello(START_TIMEOUT)?;
    Ok(Some(a11y))
}

impl AtspiAdapter {
    /// Connects to the accessibility bus if one is available and wanted. Returns `None`
    /// silently otherwise (including on every error).
    #[must_use]
    pub fn connect(app_name: &str) -> Option<Self> {
        if opted_out() {
            return None;
        }
        let conn = connect_a11y_bus().ok().flatten()?;
        Self::with_connection(conn, app_name).ok()
    }

    /// [`Self::connect`] on a worker thread, so a slow or stalled bus never delays the window.
    /// `wake` runs when the adapter is ready; the receiver disconnects when there is none.
    #[must_use]
    pub fn connect_in_background(
        app_name: &str,
        wake: impl FnOnce() + Send + 'static,
    ) -> Receiver<Self> {
        let app_name = app_name.to_owned();
        in_background(move || Self::connect(&app_name), wake)
    }

    /// Wraps an already-authenticated connection and registers with the AT-SPI registry via
    /// `Socket.Embed` (the reply is processed asynchronously).
    pub fn with_connection(mut conn: Connection, app_name: &str) -> Result<Self> {
        let bus_name = conn.unique_name().unwrap_or(":1.0").to_owned();
        let embed = Message::method_call(
            Some("org.a11y.atspi.Registry"),
            ROOT_PATH,
            Some("org.a11y.atspi.Socket"),
            "Embed",
        )
        .with_body(vec![Value::object_ref(bus_name.clone(), ROOT_PATH)]);
        let serial = conn.send(embed)?;
        Ok(Self {
            conn,
            model: Model {
                bus_name,
                app_name: app_name.replace('\0', "\u{fffd}"),
                title: app_name.replace('\0', "\u{fffd}"),
                origin: Point::new(0., 0.),
                parent_ref: (String::new(), NULL_PATH.to_owned()),
                tree: None,
                locs: HashMap::new(),
                pending: Vec::new(),
                backwards: None,
                active: true,
            },
            outbox: Vec::new(),
            embed_serial: Some(serial),
        })
    }

    /// File descriptor for `poll`.
    #[must_use]
    pub fn raw_fd(&self) -> std::os::fd::RawFd {
        self.conn.raw_fd()
    }

    /// Whether the fd should also be polled for writability.
    #[must_use]
    pub fn wants_write(&self) -> bool {
        self.conn.wants_write()
    }

    /// Sets the window title shown on the frame object.
    pub fn set_title(&mut self, title: &str) {
        self.model.title = title.replace('\0', "\u{fffd}");
    }

    /// Screen position of the window's top-left corner, used for screen-relative extents.
    pub fn set_window_origin(&mut self, origin: Point) {
        self.model.origin = origin;
    }

    /// Reads and answers whatever is pending on the socket. Returns the assistive-technology
    /// actions to perform on the UI. `Err(Disconnected)` means the bus went away; drop the
    /// adapter.
    pub fn pump(&mut self) -> Result<Vec<(WidgetId, AccessAction)>> {
        let read = self.conn.pump();
        while let Some(msg) = self.conn.next_message() {
            if let Some(reply) = self.handle_message(&msg) {
                self.outbox.push(reply);
            }
        }
        read?;
        self.flush_outbox()?;
        Ok(std::mem::take(&mut self.model.pending))
    }

    fn flush_outbox(&mut self) -> Result<()> {
        for m in std::mem::take(&mut self.outbox) {
            match self.conn.send(m) {
                // One unencodable message must not end accessibility for the window.
                Err(Error::Protocol(_)) => {}
                sent => {
                    sent?;
                }
            }
        }
        self.conn.flush()
    }

    /// Handles one incoming message, returning the reply to send (if any).
    pub fn handle_message(&mut self, msg: &Message) -> Option<Message> {
        match msg.kind {
            MessageType::MethodReturn | MessageType::Error
                if msg.reply_serial == self.embed_serial && self.embed_serial.is_some() =>
            {
                self.embed_serial = None;
                if let Some(Value::Struct(f)) = msg.body.first() {
                    if let (Some(n), Some(p)) = (
                        f.first().and_then(Value::as_str),
                        f.get(1).and_then(Value::as_str),
                    ) {
                        self.model.parent_ref = (n.to_owned(), p.to_owned());
                    }
                }
                None
            }
            MessageType::MethodCall => Some(self.dispatch_call(msg)),
            _ => None,
        }
    }

    fn dispatch_call(&mut self, msg: &Message) -> Message {
        // The registry pings the connection at / and drops applications that fail to reply.
        if let Some(r) = handle_peer(msg) {
            return r;
        }
        let path = msg.path.clone().unwrap_or_default();
        let Some(obj) = Obj::from_path(&path) else {
            return Message::error(msg, errors::UNKNOWN_OBJECT, &path);
        };
        if msg.interface.as_deref() == Some("org.freedesktop.DBus.Introspectable") {
            let children: Vec<String> = self
                .model
                .info(obj)
                .map(|i| {
                    i.children
                        .iter()
                        .map(|c| c.path().rsplit('/').next().unwrap_or("").to_owned())
                        .collect()
                })
                .unwrap_or_default();
            let xml = introspect_xml(&interface_infos(), &children);
            return introspect_call(msg, &xml)
                .unwrap_or_else(|| Message::error(msg, errors::UNKNOWN_METHOD, "Introspect"));
        }
        if let Some(r) = handle_properties(msg, &mut Props(&mut self.model)) {
            return r;
        }
        let mut queued = Vec::new();
        let reply = self.model.call(msg, obj, &mut queued);
        self.model.pending.extend(queued);
        reply
    }

    /// Installs a fresh layout snapshot and queues the resulting AT-SPI events.
    pub fn update(&mut self, layout: &LayoutNode, focused: Option<WidgetId>) -> Result<()> {
        let tree = AccessibilityTree::from_layout(layout, focused);
        self.update_tree(tree)
    }

    /// Like [`AtspiAdapter::update`] for an existing snapshot.
    pub fn update_tree(&mut self, mut tree: AccessibilityTree) -> Result<()> {
        scrub(&mut tree.root);
        if self.model.tree.as_ref() == Some(&tree) {
            return Ok(());
        }
        let old = self.model.tree.take();
        let old_locs = std::mem::take(&mut self.model.locs);
        let mut locs = HashMap::new();
        index_tree(&tree.root, Obj::Window, 0, &mut Vec::new(), &mut locs);
        self.model.locs = locs;
        if let Some(old) = &old {
            self.model.backwards = grown_to_the_front(old, &tree, self.model.backwards);
        }
        self.model.tree = Some(tree);
        match old {
            None => {
                self.emit_window("Create");
                if self.model.active {
                    self.emit_window("Activate");
                    self.emit_focus();
                }
            }
            Some(old) => {
                let new = self.model.tree.clone();
                if let Some(new) = new {
                    self.emit_changes(&old, &new, &old_locs);
                }
            }
        }
        self.flush_outbox()
    }

    fn event(
        &mut self,
        (interface, member): (&str, &str),
        obj: Obj,
        detail: &str,
        d1: i32,
        d2: i32,
        any: Value,
    ) {
        let mut m = Message::signal(&obj.path(), interface, member).with_body(vec![
            Value::string(detail),
            Value::Int32(d1),
            Value::Int32(d2),
            Value::variant(any),
            Value::dict(Type::String, Type::Variant, vec![]),
        ]);
        m.destination = None;
        self.outbox.push(m);
    }

    fn emit_window(&mut self, member: &str) {
        let name = Value::string(self.model.title.clone());
        self.event((EVENT_WINDOW, member), Obj::Window, "", 0, 0, name);
    }

    fn emit_state(&mut self, obj: Obj, bit: u32, on: bool) {
        self.event(
            (EVENT_OBJECT, "StateChanged"),
            obj,
            state_name(bit),
            i32::from(on),
            0,
            Value::Int32(0),
        );
    }

    fn emit_changes(
        &mut self,
        old: &AccessibilityTree,
        new: &AccessibilityTree,
        old_locs: &HashMap<WidgetId, Loc>,
    ) {
        let (old_nodes, new_nodes) = (old.by_id(), new.by_id());
        for change in diff_trees(old, new) {
            match change {
                AccessibilityChange::Created { id, parent } => {
                    let Some(p) = parent else { continue };
                    let index = self.model.locs.get(&id).map_or(0, |l| l.index) as i32;
                    let child = self.model.obj_ref(Obj::Node(id));
                    self.event(
                        (EVENT_OBJECT, "ChildrenChanged"),
                        Obj::Node(p),
                        "add",
                        index,
                        0,
                        child,
                    );
                }
                AccessibilityChange::Removed { id } => {
                    let Some(loc) = old_locs.get(&id) else {
                        continue;
                    };
                    let parent = match loc.parent {
                        Obj::Node(p) if self.model.locs.contains_key(&p) => Obj::Node(p),
                        Obj::Node(_) => continue,
                        other => other,
                    };
                    let child = self.model.obj_ref(Obj::Node(id));
                    self.event(
                        (EVENT_OBJECT, "ChildrenChanged"),
                        parent,
                        "remove",
                        loc.index as i32,
                        0,
                        child,
                    );
                }
                AccessibilityChange::Changed { id, changes } => {
                    let (Some(&o), Some(&n)) = (old_nodes.get(&id), new_nodes.get(&id)) else {
                        continue;
                    };
                    let obj = Obj::Node(id);
                    for c in changes {
                        match c {
                            NodeChange::Name => {
                                self.event(
                                    (EVENT_OBJECT, "PropertyChange"),
                                    obj,
                                    "accessible-name",
                                    0,
                                    0,
                                    Value::string(n.label.clone()),
                                );
                            }
                            NodeChange::Description => {
                                self.event(
                                    (EVENT_OBJECT, "PropertyChange"),
                                    obj,
                                    "accessible-description",
                                    0,
                                    0,
                                    Value::string(n.description.clone().unwrap_or_default()),
                                );
                            }
                            NodeChange::Role => {
                                self.event(
                                    (EVENT_OBJECT, "PropertyChange"),
                                    obj,
                                    "accessible-role",
                                    0,
                                    0,
                                    Value::UInt32(self.model.info(obj).map_or(0, |i| i.role)),
                                );
                            }
                            NodeChange::Value => self.emit_value(obj, o, n),
                            NodeChange::TextSelection => self.emit_caret(obj, o, n),
                            NodeChange::States => {
                                let diff =
                                    (state_bits(o) ^ state_bits(n)) & !(1u64 << state::FOCUSED);
                                let after = state_bits(n);
                                for bit in 0..64u32 {
                                    if diff & (1u64 << bit) != 0 {
                                        self.emit_state(obj, bit, after & (1u64 << bit) != 0);
                                    }
                                }
                            }
                            NodeChange::Actions | NodeChange::Bounds | NodeChange::Children => {}
                        }
                    }
                }
                AccessibilityChange::FocusMoved { from, to } => {
                    if let Some(f) = from.filter(|f| new_nodes.contains_key(f)) {
                        self.emit_state(Obj::Node(f), state::FOCUSED, false);
                    }
                    if let Some(t) = to {
                        self.emit_state(Obj::Node(t), state::FOCUSED, true);
                    }
                }
                AccessibilityChange::Announcement {
                    id,
                    text,
                    politeness,
                } => {
                    let node = new_nodes.get(&id);
                    if node.is_some_and(|n| n.access_role == AccessRole::Terminal) {
                        // A reader on Linux takes it from the `TextChanged` signal of the screen.
                        continue;
                    }
                    let level = if politeness == LivePoliteness::Assertive {
                        2
                    } else {
                        1
                    };
                    self.event(
                        (EVENT_OBJECT, "Announcement"),
                        Obj::Node(id),
                        "",
                        level,
                        0,
                        Value::string(text),
                    );
                }
            }
        }
    }

    fn emit_value(&mut self, obj: Obj, old: &AccessibilityNode, new: &AccessibilityNode) {
        if let Some((now, ..)) = number_of(new) {
            self.event(
                (EVENT_OBJECT, "PropertyChange"),
                obj,
                "accessible-value",
                0,
                0,
                Value::Double(now),
            );
        } else if has_text(new) {
            let screen = new.access_role == AccessRole::Terminal;
            let (before, now) = (self.model.words(old), self.model.words(new));
            for (came, at, text) in before.changes(&now, screen) {
                self.event(
                    (EVENT_OBJECT, "TextChanged"),
                    obj,
                    if came { "insert" } else { "delete" },
                    at as i32,
                    text.chars().count() as i32,
                    Value::string(text),
                );
            }
            // Without this a reader takes what follows a deleted letter for the place before it.
            if before.caret != now.caret && old.text_selection == new.text_selection {
                self.emit_caret(obj, old, new);
            }
        }
    }

    fn emit_caret(&mut self, obj: Obj, old: &AccessibilityNode, new: &AccessibilityNode) {
        let (before, now) = (self.model.words(old), self.model.words(new));
        let caret = now.caret as i32;
        let none = Value::Int32(0);
        self.event(
            (EVENT_OBJECT, "TextCaretMoved"),
            obj,
            "",
            caret,
            0,
            none.clone(),
        );
        if !(before.selection.is_empty() && now.selection.is_empty()) {
            self.event((EVENT_OBJECT, "TextSelectionChanged"), obj, "", 0, 0, none);
        }
    }

    /// Says whether the window has the keyboard. A reader follows the active window and starts at
    /// what has the focus there when the person comes back to it.
    ///
    /// # Errors
    /// The bus is gone.
    pub fn set_active(&mut self, active: bool) -> Result<()> {
        if std::mem::replace(&mut self.model.active, active) == active || self.model.tree.is_none()
        {
            return Ok(());
        }
        self.emit_window(if active { "Activate" } else { "Deactivate" });
        self.emit_state(Obj::Window, state::ACTIVE, active);
        if active {
            self.emit_focus();
        }
        self.flush_outbox()
    }

    /// Says which control has the keyboard. A reader does not ask when a window becomes active.
    fn emit_focus(&mut self) {
        let focused = self.model.tree.as_ref().and_then(|t| t.focused());
        if let Some(id) = focused.map(|n| n.id) {
            self.emit_state(Obj::Node(id), state::FOCUSED, true);
        }
    }

    /// Messages queued for sending (exposed for tests that drive the adapter without a socket).
    #[must_use]
    pub fn queued_signals(&self) -> &[Message] {
        &self.outbox
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_stalled_connection_does_not_block_the_caller() {
        let (release, stalled) = mpsc::channel::<u8>();
        let (woke, wakes) = mpsc::channel();
        let ready = in_background(
            move || stalled.recv().ok(),
            move || {
                let _ = woke.send(());
            },
        );
        assert!(ready.try_recv().is_err());
        release.send(7).ok();
        assert!(wakes.recv_timeout(Duration::from_secs(5)).is_ok());
        assert_eq!(ready.try_recv().ok(), Some(7));
    }
}
