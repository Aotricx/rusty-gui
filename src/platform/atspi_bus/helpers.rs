//! Server-side helpers for the standard `org.freedesktop.DBus.*` interfaces.
use super::errors;
use super::message::Message;
use super::types::{Type, Value};

/// Property storage queried by [`handle_properties`].
pub trait PropertySource {
    /// Reads a property (unwrapped from any variant), or `None` if unknown.
    fn get_property(&self, path: &str, interface: &str, name: &str) -> Option<Value>;
    /// All readable properties of `interface`; `None` if the object or interface is unknown.
    fn all_properties(&self, path: &str, interface: &str) -> Option<Vec<(String, Value)>>;
    /// Writes a property. `Err` carries a D-Bus error name.
    fn set_property(
        &mut self,
        path: &str,
        interface: &str,
        name: &str,
        value: &Value,
    ) -> Result<(), &'static str> {
        let _ = (path, interface, name, value);
        Err(errors::PROPERTY_READ_ONLY)
    }
}

/// Builds a `Get` call body helper.
#[must_use]
pub fn properties_get(interface: &str, name: &str) -> Vec<Value> {
    vec![Value::string(interface), Value::string(name)]
}
/// Builds a `GetAll` call body helper.
#[must_use]
pub fn properties_get_all(interface: &str) -> Vec<Value> {
    vec![Value::string(interface)]
}
/// Builds a `Set` call body helper.
#[must_use]
pub fn properties_set(interface: &str, name: &str, value: Value) -> Vec<Value> {
    vec![
        Value::string(interface),
        Value::string(name),
        Value::variant(value),
    ]
}

/// Answers `org.freedesktop.DBus.Properties` calls. Returns `None` for other messages.
pub fn handle_properties(msg: &Message, source: &mut dyn PropertySource) -> Option<Message> {
    if msg.interface.as_deref() != Some("org.freedesktop.DBus.Properties") {
        return None;
    }
    let path = msg.path.clone().unwrap_or_default();
    let text = |i: usize| msg.body.get(i).and_then(Value::as_str).map(str::to_owned);
    let bad = || Some(Message::error(msg, errors::INVALID_ARGS, "bad arguments"));
    match msg.member.as_deref()? {
        "Get" => {
            let (Some(i), Some(n)) = (text(0), text(1)) else {
                return bad();
            };
            Some(match source.get_property(&path, &i, &n) {
                Some(v) => Message::method_return(msg, vec![Value::variant(v)]),
                None => Message::error(msg, errors::UNKNOWN_PROPERTY, &format!("{i}.{n}")),
            })
        }
        "GetAll" => {
            let Some(i) = text(0) else { return bad() };
            Some(match source.all_properties(&path, &i) {
                Some(props) => {
                    let entries = props
                        .into_iter()
                        .map(|(k, v)| (Value::string(k), Value::variant(v)))
                        .collect();
                    Message::method_return(
                        msg,
                        vec![Value::dict(Type::String, Type::Variant, entries)],
                    )
                }
                None => Message::error(msg, errors::UNKNOWN_INTERFACE, &i),
            })
        }
        "Set" => {
            let (Some(i), Some(n), Some(v)) = (text(0), text(1), msg.body.get(2)) else {
                return bad();
            };
            Some(
                match source.set_property(&path, &i, &n, v.unwrap_variant()) {
                    Ok(()) => Message::method_return(msg, Vec::new()),
                    Err(name) => Message::error(msg, name, &format!("{i}.{n}")),
                },
            )
        }
        other => Some(Message::error(msg, errors::UNKNOWN_METHOD, other)),
    }
}

/// Answers `org.freedesktop.DBus.Peer` (`Ping`, `GetMachineId`).
pub fn handle_peer(msg: &Message) -> Option<Message> {
    if msg.interface.as_deref() != Some("org.freedesktop.DBus.Peer") {
        return None;
    }
    Some(match msg.member.as_deref() {
        Some("Ping") => Message::method_return(msg, Vec::new()),
        Some("GetMachineId") => {
            Message::method_return(msg, vec![Value::string("00000000000000000000000000000000")])
        }
        _ => Message::error(msg, errors::UNKNOWN_METHOD, "Peer"),
    })
}

/// One method argument: `(direction "in"/"out", name, signature)`.
pub type ArgInfo = (&'static str, &'static str, &'static str);

/// Introspection data for a method.
#[derive(Debug, Clone)]
pub struct MethodInfo {
    /// Method name.
    pub name: &'static str,
    /// Arguments.
    pub args: Vec<ArgInfo>,
}
/// Introspection data for a signal.
#[derive(Debug, Clone)]
pub struct SignalInfo {
    /// Signal name.
    pub name: &'static str,
    /// `(name, signature)` arguments.
    pub args: Vec<(&'static str, &'static str)>,
}
/// Introspection data for a property.
#[derive(Debug, Clone)]
pub struct PropertyInfo {
    /// Property name.
    pub name: &'static str,
    /// Type signature.
    pub signature: &'static str,
    /// `"read"`, `"write"` or `"readwrite"`.
    pub access: &'static str,
}
/// Introspection data for an interface.
#[derive(Debug, Clone)]
pub struct InterfaceInfo {
    /// Interface name.
    pub name: &'static str,
    /// Methods.
    pub methods: Vec<MethodInfo>,
    /// Signals.
    pub signals: Vec<SignalInfo>,
    /// Properties.
    pub properties: Vec<PropertyInfo>,
}

fn escape_xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Renders an introspection document for an object with `interfaces` and `children` (relative
/// node names).
#[must_use]
pub fn introspect_xml(interfaces: &[InterfaceInfo], children: &[String]) -> String {
    let mut x = String::from(
        "<!DOCTYPE node PUBLIC \"-//freedesktop//DTD D-BUS Object Introspection 1.0//EN\" \
         \"http://www.freedesktop.org/standards/dbus/1.0/introspect.dtd\">\n<node>\n",
    );
    x.push_str(
        " <interface name=\"org.freedesktop.DBus.Introspectable\">\n  <method name=\"Introspect\">\n   <arg name=\"xml_data\" type=\"s\" direction=\"out\"/>\n  </method>\n </interface>\n",
    );
    for i in interfaces {
        x.push_str(&format!(" <interface name=\"{}\">\n", escape_xml(i.name)));
        for m in &i.methods {
            x.push_str(&format!("  <method name=\"{}\">\n", m.name));
            for (dir, name, sig) in &m.args {
                x.push_str(&format!(
                    "   <arg name=\"{name}\" type=\"{sig}\" direction=\"{dir}\"/>\n"
                ));
            }
            x.push_str("  </method>\n");
        }
        for s in &i.signals {
            x.push_str(&format!("  <signal name=\"{}\">\n", s.name));
            for (name, sig) in &s.args {
                x.push_str(&format!("   <arg name=\"{name}\" type=\"{sig}\"/>\n"));
            }
            x.push_str("  </signal>\n");
        }
        for p in &i.properties {
            x.push_str(&format!(
                "  <property name=\"{}\" type=\"{}\" access=\"{}\"/>\n",
                p.name, p.signature, p.access
            ));
        }
        x.push_str(" </interface>\n");
    }
    for c in children {
        x.push_str(&format!(" <node name=\"{}\"/>\n", escape_xml(c)));
    }
    x.push_str("</node>\n");
    x
}

/// Answers `Introspect` with `xml`. Returns `None` for other messages.
pub fn introspect_call(msg: &Message, xml: &str) -> Option<Message> {
    if msg.is_call("org.freedesktop.DBus.Introspectable", "Introspect") {
        Some(Message::method_return(msg, vec![Value::string(xml)]))
    } else {
        None
    }
}
