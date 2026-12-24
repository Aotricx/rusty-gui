//! The two input method frameworks of Linux desktops, spoken to over D-Bus like the GTK and Qt
//! modules do. Both show their own candidate window at the spot the client names.

use super::Press;
use crate::platform::atspi_bus::{
    Connection, Error, Message, MessageType, Result, Type, Value, flags, session_bus_address,
};
use std::path::PathBuf;
use std::time::Duration;

/// Longest wait for an answer while connecting, on a worker thread.
const PATIENCE: Duration = Duration::from_secs(3);
const RELEASE: u32 = 1 << 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Framework {
    Ibus,
    Fcitx,
}

/// What the input method said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Heard {
    /// The text being composed and its caret in bytes. `keep` says that leaving the field commits
    /// it, as for a Korean syllable.
    Preedit {
        text: String,
        caret: usize,
        keep: bool,
    },
    Commit(String),
    /// Whether it used the key sent with this serial.
    Answer {
        serial: u32,
        used: bool,
    },
    /// A key it wants the field to get.
    Key(Press),
    /// It ended, or no longer knows this input context.
    Gone,
}

/// An input context.
pub(super) struct Client {
    conn: Connection,
    framework: Framework,
    name: String,
    path: String,
}

impl Client {
    /// Finds the running framework. Blocks, so call it on a worker.
    pub(super) fn connect() -> Option<Self> {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        for framework in order(&var)? {
            let client = match framework {
                Framework::Ibus => ibus_addresses(&var)
                    .iter()
                    .find_map(|address| Self::ibus(address).ok()),
                Framework::Fcitx => session_bus_address()
                    .and_then(|address| Self::fcitx(&address, &var("DISPLAY")).ok()),
            };
            if client.is_some() {
                return client;
            }
        }
        None
    }

    fn ibus(address: &str) -> Result<Self> {
        let mut conn = Connection::connect(address, PATIENCE)?;
        conn.hello(PATIENCE)?;
        let name = "org.freedesktop.IBus";
        let create = Message::method_call(
            Some(name),
            "/org/freedesktop/IBus",
            Some(name),
            "CreateInputContext",
        )
        .with_body(vec![Value::string("rusty-gui")]);
        let path = object_path(&conn.call_blocking(create, PATIENCE)?)?;
        let mut client = Self {
            conn,
            framework: Framework::Ibus,
            name: name.into(),
            path,
        };
        // It shows the text in place and hears about the focus: preedit 1, focus 8.
        client.call("SetCapabilities", vec![Value::UInt32(1 | 8)])?;
        // Then the text also says whether it is to be kept when the field is left.
        let set = Message::method_call(
            Some(name),
            &client.path,
            Some("org.freedesktop.DBus.Properties"),
            "Set",
        )
        .with_body(vec![
            Value::string(client.interface()),
            Value::string("ClientCommitPreedit"),
            Value::variant(Value::Struct(vec![Value::Bool(true)])),
        ]);
        client.conn.send(set)?;
        Ok(client)
    }

    fn fcitx(address: &str, display: &str) -> Result<Self> {
        let mut conn = Connection::connect(address, PATIENCE)?;
        conn.hello(PATIENCE)?;
        // The second name is that of version 4 as well. Asking who owns a name starts nothing,
        // unlike a call to it.
        let mut owner = Err(Error::Disconnected);
        for name in ["org.fcitx.Fcitx5", "org.freedesktop.portal.Fcitx"] {
            let ask = Message::method_call(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetNameOwner",
            )
            .with_body(vec![Value::string(name)]);
            owner = conn.call_blocking(ask, PATIENCE).map(|_| name);
            if owner.is_ok() {
                break;
            }
        }
        let name = owner?;
        let pair = |key: &str, value: String| {
            Value::Struct(vec![Value::string(key), Value::string(value)])
        };
        let create = Message::method_call(
            Some(name),
            "/org/freedesktop/portal/inputmethod",
            Some("org.fcitx.Fcitx.InputMethod1"),
            "CreateInputContext",
        )
        .with_body(vec![Value::Array(
            Type::Struct(vec![Type::String, Type::String]),
            vec![
                pair("program", "rusty-gui".into()),
                pair("display", format!("x11:{display}")),
            ],
        )]);
        let path = object_path(&conn.call_blocking(create, PATIENCE)?)?;
        let mut client = Self {
            conn,
            framework: Framework::Fcitx,
            name: name.into(),
            path,
        };
        // The bus stays when the framework ends, so ask to be told.
        let watch = Message::method_call(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "AddMatch",
        )
        .with_body(vec![Value::string(format!(
            "type='signal',sender='org.freedesktop.DBus',member='NameOwnerChanged',arg0='{name}'"
        ))]);
        client.conn.send(watch)?;
        // Preedit, with formatting, and this side commits it when the field is left.
        let abilities = 1 << 1 | 1 << 4 | 1 << 5;
        client.call("SetCapability", vec![Value::UInt64(abilities)])?;
        Ok(client)
    }

    fn interface(&self) -> &'static str {
        match self.framework {
            Framework::Ibus => "org.freedesktop.IBus.InputContext",
            Framework::Fcitx => "org.fcitx.Fcitx.InputContext1",
        }
    }

    fn call(&mut self, method: &str, body: Vec<Value>) -> Result<u32> {
        let mut call =
            Message::method_call(Some(&self.name), &self.path, Some(self.interface()), method)
                .with_body(body);
        // A person who ended the framework does not want it started by the next key.
        call.flags |= flags::NO_AUTO_START;
        self.conn.send(call)
    }

    pub(super) fn focus(&mut self, on: bool) -> Result<()> {
        self.call(if on { "FocusIn" } else { "FocusOut" }, vec![])
            .map(drop)
    }

    /// Forgets what is being composed.
    pub(super) fn reset(&mut self) -> Result<()> {
        self.call("Reset", vec![]).map(drop)
    }

    /// Where the caret is on the screen, in pixels: x, y, width and height.
    pub(super) fn place(&mut self, spot: [i32; 4]) -> Result<()> {
        let method = match self.framework {
            Framework::Ibus => "SetCursorLocation",
            Framework::Fcitx => "SetCursorRect",
        };
        self.call(method, spot.map(Value::Int32).to_vec()).map(drop)
    }

    /// Offers a key. The answer comes as [`Heard::Answer`] with the returned serial.
    pub(super) fn offer(&mut self, press: &Press) -> Result<u32> {
        let body = match self.framework {
            // IBus counts keys like the kernel, eight below X.
            Framework::Ibus => vec![
                Value::UInt32(press.symbol),
                Value::UInt32(press.code.saturating_sub(8)),
                Value::UInt32(press.state | if press.release { RELEASE } else { 0 }),
            ],
            Framework::Fcitx => vec![
                Value::UInt32(press.symbol),
                Value::UInt32(press.code),
                Value::UInt32(press.state),
                Value::Bool(press.release),
                Value::UInt32(press.time),
            ],
        };
        self.call("ProcessKeyEvent", body)
    }

    pub(super) fn raw_fd(&self) -> i32 {
        self.conn.raw_fd()
    }
    pub(super) fn wants_write(&self) -> bool {
        self.conn.wants_write()
    }

    /// Takes everything that arrived. An error says that the framework is gone.
    pub(super) fn hear(&mut self) -> Result<Vec<Heard>> {
        self.conn.pump()?;
        let mut heard = Vec::new();
        while let Some(message) = self.conn.next_message() {
            heard.extend(self.read(&message));
        }
        Ok(heard)
    }

    fn read(&self, m: &Message) -> Option<Heard> {
        match m.kind {
            // Only a key waits for its answer, but no call fails while the framework is well.
            MessageType::Error => return Some(Heard::Gone),
            MessageType::MethodReturn => {
                return Some(Heard::Answer {
                    serial: m.reply_serial?,
                    used: matches!(m.body.first(), Some(Value::Bool(true))),
                });
            }
            MessageType::Signal => {}
            MessageType::MethodCall => return None,
        }
        if m.is_signal("org.freedesktop.DBus", "NameOwnerChanged") {
            let whose = m.body.first().and_then(Value::as_str);
            return (whose == Some(&self.name)).then_some(Heard::Gone);
        }
        if m.path.as_deref() != Some(&self.path) || m.interface.as_deref() != Some(self.interface())
        {
            return None;
        }
        let number = |i: usize| match m.body.get(i) {
            Some(Value::UInt32(n)) => Some(*n),
            _ => None,
        };
        match (self.framework, m.member.as_deref()?) {
            (Framework::Ibus, "CommitText") => Some(Heard::Commit(ibus_text(m.body.first()?)?)),
            (Framework::Ibus, "UpdatePreeditText" | "UpdatePreeditTextWithMode") => {
                let visible = matches!(m.body.get(2), Some(Value::Bool(true)));
                let text = if visible {
                    ibus_text(m.body.first()?)?
                } else {
                    String::new()
                };
                let caret = text
                    .char_indices()
                    .nth(number(1)? as usize)
                    .map_or(text.len(), |(at, _)| at);
                Some(Heard::Preedit {
                    text,
                    caret,
                    keep: number(3) == Some(1),
                })
            }
            (Framework::Ibus, "HidePreeditText") => Some(Heard::Preedit {
                text: String::new(),
                caret: 0,
                keep: false,
            }),
            (Framework::Ibus, "ForwardKeyEvent") => {
                let state = number(2)?;
                Some(Heard::Key(Press {
                    symbol: number(0)?,
                    code: number(1)?.saturating_add(8),
                    state: state & !RELEASE,
                    release: state & RELEASE != 0,
                    ..Press::default()
                }))
            }
            (Framework::Fcitx, "CommitString") => {
                Some(Heard::Commit(m.body.first()?.as_str()?.to_owned()))
            }
            (Framework::Fcitx, "UpdateFormattedPreedit") => {
                let Value::Array(_, parts) = m.body.first()? else {
                    return None;
                };
                let text: String = parts
                    .iter()
                    .filter_map(|part| match part {
                        Value::Struct(fields) => fields.first()?.as_str(),
                        _ => None,
                    })
                    .collect();
                // Bytes, or a negative number when the caret is hidden.
                let caret = match m.body.get(1) {
                    Some(Value::Int32(at)) => usize::try_from(*at).ok(),
                    _ => None,
                }
                .filter(|&at| text.is_char_boundary(at))
                .unwrap_or(text.len());
                Some(Heard::Preedit {
                    text,
                    caret,
                    keep: true,
                })
            }
            (Framework::Fcitx, "ForwardKey") => Some(Heard::Key(Press {
                symbol: number(0)?,
                state: number(1)?,
                release: matches!(m.body.get(2), Some(Value::Bool(true))),
                ..Press::default()
            })),
            _ => None,
        }
    }
}

fn object_path(body: &[Value]) -> Result<String> {
    match body.first() {
        Some(Value::ObjectPath(path)) => Ok(path.clone()),
        _ => Err(Error::Protocol("no input context".into())),
    }
}

/// The string in an `IBusText`: a variant with a struct of a type name, attachments, the string
/// and its colors.
fn ibus_text(value: &Value) -> Option<String> {
    match value {
        Value::Variant(inner) => ibus_text(inner),
        Value::Struct(fields) => Some(fields.get(2)?.as_str()?.to_owned()),
        _ => None,
    }
}

/// The frameworks to try. The settings every toolkit reads name one, otherwise the one that runs
/// is taken. `None` when the person turned input methods off with `XMODIFIERS=@im=none`.
fn order(var: &dyn Fn(&str) -> String) -> Option<Vec<Framework>> {
    use Framework::{Fcitx, Ibus};
    let classic = var("XMODIFIERS");
    if classic.contains("@im=none") {
        return None;
    }
    let named = [
        classic,
        var("GTK_IM_MODULE"),
        var("QT_IM_MODULE"),
        var("SDL_IM_MODULE"),
    ];
    Some(
        named
            .iter()
            .find_map(|value| {
                if value.contains("fcitx") {
                    Some(vec![Fcitx, Ibus])
                } else if value.contains("ibus") {
                    Some(vec![Ibus, Fcitx])
                } else {
                    None
                }
            })
            .unwrap_or_else(|| vec![Fcitx, Ibus]),
    )
}

/// Where IBus listens: named by the environment, or written to a file for each display.
fn ibus_addresses(var: &dyn Fn(&str) -> String) -> Vec<String> {
    let named = var("IBUS_ADDRESS");
    if !named.is_empty() {
        return vec![named];
    }
    let machine = ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .iter()
        .find_map(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let config = match var("XDG_CONFIG_HOME") {
        own if own.is_empty() => PathBuf::from(var("HOME")).join(".config"),
        own => PathBuf::from(own),
    };
    let file = match var("IBUS_ADDRESS_FILE") {
        own if own.is_empty() => None,
        own => Some(PathBuf::from(own)),
    };
    let known = ibus_files(machine.trim(), &var("DISPLAY"), &var("WAYLAND_DISPLAY"))
        .into_iter()
        .map(|name| config.join("ibus/bus").join(name));
    file.into_iter()
        .chain(known)
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .filter_map(|text| {
            text.lines()
                .find_map(|line| line.strip_prefix("IBUS_ADDRESS="))
                .map(str::to_owned)
        })
        .collect()
}

/// The files IBus may have written its address to, for `host:number.screen`.
fn ibus_files(machine: &str, display: &str, wayland: &str) -> Vec<String> {
    let mut names = Vec::new();
    if !wayland.is_empty() {
        names.push(format!("{machine}-unix-{wayland}"));
    }
    let (host, rest) = display.rsplit_once(':').unwrap_or(("", display));
    let number = rest.split('.').next().unwrap_or(rest);
    let host = if host.is_empty() { "unix" } else { host };
    names.push(format!("{machine}-{host}-{number}"));
    names
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::os::unix::net::UnixStream;

    /// A client, and the other end of its connection as the framework.
    pub(in super::super) fn pair(framework: Framework) -> (Client, Connection) {
        let (ours, theirs) = UnixStream::pair().expect("socket pair");
        let client = Client {
            conn: Connection::from_authenticated(ours).expect("client"),
            framework,
            name: "org.example.Framework".into(),
            path: "/context/1".into(),
        };
        (
            client,
            Connection::from_authenticated(theirs).expect("framework"),
        )
    }

    pub(in super::super) fn say(
        framework: &mut Connection,
        client: &Client,
        member: &str,
        body: Vec<Value>,
    ) {
        framework
            .send(Message::signal(&client.path, client.interface(), member).with_body(body))
            .expect("signal");
    }

    pub(in super::super) fn ibus_string(text: &str) -> Value {
        Value::variant(Value::Struct(vec![
            Value::string("IBusText"),
            Value::dict(Type::String, Type::Variant, vec![]),
            Value::string(text),
            Value::variant(Value::string("colors")),
        ]))
    }

    #[test]
    fn the_settings_of_the_desktop_choose_the_framework() {
        use Framework::{Fcitx, Ibus};
        for (name, value, expected) in [
            ("XMODIFIERS", "@im=ibus", Some([Ibus, Fcitx])),
            ("GTK_IM_MODULE", "fcitx5", Some([Fcitx, Ibus])),
            ("QT_IM_MODULE", "ibus", Some([Ibus, Fcitx])),
            ("LANG", "ja_JP.UTF-8", Some([Fcitx, Ibus])),
            ("XMODIFIERS", "@im=none", None),
        ] {
            let var = |asked: &str| {
                if asked == name {
                    value.into()
                } else {
                    String::new()
                }
            };
            assert_eq!(order(&var), expected.map(|v| v.to_vec()), "{name}={value}");
        }
    }

    #[test]
    fn ibus_is_found_for_each_kind_of_display() {
        assert_eq!(ibus_files("m", ":0", ""), ["m-unix-0"]);
        assert_eq!(
            ibus_files("m", ":1.0", "wayland-0"),
            ["m-unix-wayland-0", "m-unix-1"]
        );
        assert_eq!(ibus_files("m", "far:10.0", ""), ["m-far-10"]);
    }

    #[test]
    fn both_frameworks_tell_text_caret_and_answers() {
        let (mut ibus, mut far) = pair(Framework::Ibus);
        say(
            &mut far,
            &ibus,
            "UpdatePreeditTextWithMode",
            vec![
                ibus_string("にほんご"),
                Value::UInt32(2),
                Value::Bool(true),
                Value::UInt32(1),
            ],
        );
        say(&mut far, &ibus, "CommitText", vec![ibus_string("日本語")]);
        say(&mut far, &ibus, "HidePreeditText", vec![]);
        say(
            &mut far,
            &ibus,
            "ForwardKeyEvent",
            vec![
                Value::UInt32(0xff0d),
                Value::UInt32(28),
                Value::UInt32(RELEASE | 1),
            ],
        );
        let nothing = Heard::Preedit {
            text: String::new(),
            caret: 0,
            keep: false,
        };
        assert_eq!(
            ibus.hear().expect("alive"),
            [
                Heard::Preedit {
                    text: "にほんご".into(),
                    caret: 6,
                    keep: true
                },
                Heard::Commit("日本語".into()),
                nothing,
                Heard::Key(Press {
                    symbol: 0xff0d,
                    code: 36,
                    state: 1,
                    release: true,
                    ..Press::default()
                }),
            ]
        );

        let (mut fcitx, mut far) = pair(Framework::Fcitx);
        let part = |text: &str| Value::Struct(vec![Value::string(text), Value::Int32(8)]);
        let parts = Type::Struct(vec![Type::String, Type::Int32]);
        say(
            &mut far,
            &fcitx,
            "UpdateFormattedPreedit",
            vec![
                Value::Array(parts, vec![part("ni "), part("hao")]),
                Value::Int32(3),
            ],
        );
        say(
            &mut far,
            &fcitx,
            "CommitString",
            vec![Value::string("你好")],
        );
        assert_eq!(
            fcitx.hear().expect("alive"),
            [
                Heard::Preedit {
                    text: "ni hao".into(),
                    caret: 3,
                    keep: true
                },
                Heard::Commit("你好".into()),
            ]
        );
        drop(far);
        assert!(fcitx.hear().is_err(), "a framework that ended is noticed");
    }
}
