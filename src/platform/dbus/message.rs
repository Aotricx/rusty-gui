//! D-Bus messages: header fields, framing, encoding and decoding.
use super::types::{Type, Value, parse_signature};
use super::wire::{Reader, Writer, valid_object_path};
use super::{Result, protocol};

/// Maximum total message length (128 MiB).
pub const MAX_MESSAGE: usize = 128 * 1024 * 1024;
const MAX_FIELDS: usize = 64 * 1024 * 1024;
const FIXED_HEADER: usize = 16;

/// Message flag bits.
pub mod flags {
    /// The sender does not expect a reply.
    pub const NO_REPLY_EXPECTED: u8 = 0x1;
    /// The bus must not auto-start the destination.
    pub const NO_AUTO_START: u8 = 0x2;
}

/// Message kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageType {
    /// Method invocation.
    MethodCall = 1,
    /// Successful reply.
    MethodReturn = 2,
    /// Error reply.
    Error = 3,
    /// Broadcast or unicast signal.
    Signal = 4,
}

impl MessageType {
    fn from_u8(v: u8) -> Result<Self> {
        Ok(match v {
            1 => Self::MethodCall,
            2 => Self::MethodReturn,
            3 => Self::Error,
            4 => Self::Signal,
            _ => return protocol(format!("unknown message type {v}")),
        })
    }
}

/// A complete D-Bus message.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// Kind of message.
    pub kind: MessageType,
    /// Flag bits, see [`flags`].
    pub flags: u8,
    /// Serial; `0` means "assign on send".
    pub serial: u32,
    /// Object path (calls and signals).
    pub path: Option<String>,
    /// Interface name.
    pub interface: Option<String>,
    /// Method or signal name.
    pub member: Option<String>,
    /// Error name (errors).
    pub error_name: Option<String>,
    /// Serial this message answers (replies and errors).
    pub reply_serial: Option<u32>,
    /// Destination bus name.
    pub destination: Option<String>,
    /// Sender bus name (filled by the bus).
    pub sender: Option<String>,
    /// Number of file descriptors accompanying the message.
    pub unix_fds: Option<u32>,
    /// Body arguments.
    pub body: Vec<Value>,
}

impl Message {
    fn blank(kind: MessageType) -> Self {
        Self {
            kind,
            flags: 0,
            serial: 0,
            path: None,
            interface: None,
            member: None,
            error_name: None,
            reply_serial: None,
            destination: None,
            sender: None,
            unix_fds: None,
            body: Vec::new(),
        }
    }

    /// Builds a method call.
    #[must_use]
    pub fn method_call(
        destination: Option<&str>,
        path: &str,
        interface: Option<&str>,
        member: &str,
    ) -> Self {
        let mut m = Self::blank(MessageType::MethodCall);
        m.destination = destination.map(str::to_owned);
        m.path = Some(path.to_owned());
        m.interface = interface.map(str::to_owned);
        m.member = Some(member.to_owned());
        m
    }

    /// Builds a signal.
    #[must_use]
    pub fn signal(path: &str, interface: &str, member: &str) -> Self {
        let mut m = Self::blank(MessageType::Signal);
        m.flags = flags::NO_REPLY_EXPECTED;
        m.path = Some(path.to_owned());
        m.interface = Some(interface.to_owned());
        m.member = Some(member.to_owned());
        m
    }

    /// Builds the successful reply to `call`.
    #[must_use]
    pub fn method_return(call: &Self, body: Vec<Value>) -> Self {
        let mut m = Self::blank(MessageType::MethodReturn);
        m.flags = flags::NO_REPLY_EXPECTED;
        m.reply_serial = Some(call.serial);
        m.destination.clone_from(&call.sender);
        m.body = body;
        m
    }

    /// Builds an error reply to `call` with a text message.
    #[must_use]
    pub fn error(call: &Self, name: &str, text: &str) -> Self {
        let mut m = Self::blank(MessageType::Error);
        m.flags = flags::NO_REPLY_EXPECTED;
        m.error_name = Some(name.to_owned());
        m.reply_serial = Some(call.serial);
        m.destination.clone_from(&call.sender);
        m.body = vec![Value::string(text)];
        m
    }

    /// Sets the body.
    #[must_use]
    pub fn with_body(mut self, body: Vec<Value>) -> Self {
        self.body = body;
        self
    }

    /// Signature of the body.
    #[must_use]
    pub fn body_signature(&self) -> String {
        self.body.iter().map(Value::signature).collect()
    }

    /// Whether this is a method call for `interface.member`.
    #[must_use]
    pub fn is_call(&self, interface: &str, member: &str) -> bool {
        self.kind == MessageType::MethodCall
            && self.interface.as_deref() == Some(interface)
            && self.member.as_deref() == Some(member)
    }

    /// Whether this is a signal `interface.member`.
    #[must_use]
    pub fn is_signal(&self, interface: &str, member: &str) -> bool {
        self.kind == MessageType::Signal
            && self.interface.as_deref() == Some(interface)
            && self.member.as_deref() == Some(member)
    }

    fn validate(&self) -> Result<()> {
        let need = |ok: bool, what: &str| {
            if ok {
                Ok(())
            } else {
                protocol(format!("missing required header field: {what}"))
            }
        };
        match self.kind {
            MessageType::MethodCall => {
                need(self.path.is_some(), "PATH")?;
                need(self.member.is_some(), "MEMBER")?;
            }
            MessageType::Signal => {
                need(self.path.is_some(), "PATH")?;
                need(self.interface.is_some(), "INTERFACE")?;
                need(self.member.is_some(), "MEMBER")?;
            }
            MessageType::Error => {
                need(self.error_name.is_some(), "ERROR_NAME")?;
                need(self.reply_serial.is_some(), "REPLY_SERIAL")?;
            }
            MessageType::MethodReturn => need(self.reply_serial.is_some(), "REPLY_SERIAL")?,
        }
        Ok(())
    }

    /// Encodes to little-endian wire bytes. The serial must already be non-zero.
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        if self.serial == 0 {
            return protocol("message serial must be non-zero");
        }
        let mut body = Writer::new();
        for v in &self.body {
            body.write_value(v)?;
        }
        let mut fields = Writer::new();
        let mut field = |code: u8, value: Value| -> Result<()> {
            fields.align(8);
            fields.write_u8(code);
            fields.write_signature(&value.signature())?;
            fields.write_value(&value)
        };
        if let Some(p) = &self.path {
            field(1, Value::path(p.clone()))?;
        }
        if let Some(s) = &self.interface {
            field(2, Value::string(s.clone()))?;
        }
        if let Some(s) = &self.member {
            field(3, Value::string(s.clone()))?;
        }
        if let Some(s) = &self.error_name {
            field(4, Value::string(s.clone()))?;
        }
        if let Some(n) = self.reply_serial {
            field(5, Value::UInt32(n))?;
        }
        if let Some(s) = &self.destination {
            field(6, Value::string(s.clone()))?;
        }
        if let Some(s) = &self.sender {
            field(7, Value::string(s.clone()))?;
        }
        if !self.body.is_empty() {
            field(8, Value::Signature(self.body_signature()))?;
        }
        if let Some(n) = self.unix_fds {
            field(9, Value::UInt32(n))?;
        }
        let total = FIXED_HEADER + fields.buf.len().div_ceil(8) * 8 + body.buf.len();
        if total > MAX_MESSAGE {
            return protocol("message exceeds 128 MiB");
        }
        let mut out = Writer::new();
        out.write_u8(b'l');
        out.write_u8(self.kind as u8);
        out.write_u8(self.flags);
        out.write_u8(1);
        out.write_u32(body.buf.len() as u32);
        out.write_u32(self.serial);
        out.write_u32(fields.buf.len() as u32);
        out.buf.extend_from_slice(&fields.buf);
        out.align(8);
        out.buf.extend_from_slice(&body.buf);
        Ok(out.buf)
    }

    /// Given the bytes received so far, returns the total length of the first message once the
    /// fixed 16-byte prefix is available, `Ok(None)` if more bytes are needed, or an error for
    /// an invalid prefix.
    pub fn frame_len(prefix: &[u8]) -> Result<Option<usize>> {
        if prefix.len() < FIXED_HEADER {
            return Ok(None);
        }
        let big = match prefix[0] {
            b'l' => false,
            b'B' => true,
            other => return protocol(format!("bad endianness marker {other:#x}")),
        };
        if prefix[3] != 1 {
            return protocol("unsupported protocol version");
        }
        let u32_at = |i: usize| -> usize {
            let b = [prefix[i], prefix[i + 1], prefix[i + 2], prefix[i + 3]];
            (if big {
                u32::from_be_bytes(b)
            } else {
                u32::from_le_bytes(b)
            }) as usize
        };
        let body = u32_at(4);
        let fields = u32_at(12);
        if fields > MAX_FIELDS || body > MAX_MESSAGE {
            return protocol("header or body too large");
        }
        let total = FIXED_HEADER + fields.div_ceil(8) * 8 + body;
        if total > MAX_MESSAGE {
            return protocol("message exceeds 128 MiB");
        }
        Ok(Some(total))
    }

    /// Decodes exactly one message occupying all of `data`.
    pub fn decode(data: &[u8]) -> Result<Self> {
        let Some(total) = Self::frame_len(data)? else {
            return protocol("truncated header");
        };
        if data.len() != total {
            return protocol("message length does not match its header");
        }
        let big = data[0] == b'B';
        let kind = MessageType::from_u8(data[1])?;
        let mut r = Reader::new(data, big);
        r.pos = 4;
        let body_len = r.read_u32()? as usize;
        let serial = r.read_u32()?;
        if serial == 0 {
            return protocol("zero serial");
        }
        let fields = r.read_value(&Type::parse("a(yv)")?)?;
        r.align(8)?;
        if data.len() - r.pos != body_len {
            return protocol("body length mismatch");
        }
        let mut m = Self::blank(kind);
        m.flags = data[2];
        m.serial = serial;
        let mut signature = String::new();
        for entry in fields.as_array().unwrap_or_default() {
            let Some([Value::Byte(code), Value::Variant(v)]) = entry.as_struct() else {
                return protocol("malformed header field");
            };
            let text = || v.as_str().map(str::to_owned);
            match (*code, v.as_ref()) {
                (1, Value::ObjectPath(p)) if valid_object_path(p) => m.path = Some(p.clone()),
                (2, Value::Str(_)) => m.interface = text(),
                (3, Value::Str(_)) => m.member = text(),
                (4, Value::Str(_)) => m.error_name = text(),
                (5, Value::UInt32(n)) => m.reply_serial = Some(*n),
                (6, Value::Str(_)) => m.destination = text(),
                (7, Value::Str(_)) => m.sender = text(),
                (8, Value::Signature(s)) => signature.clone_from(s),
                (9, Value::UInt32(n)) => m.unix_fds = Some(*n),
                (1..=9, _) => return protocol(format!("header field {code} has wrong type")),
                _ => {}
            }
        }
        m.validate()?;
        if body_len == 0 {
            if !signature.is_empty() {
                return protocol("signature without body");
            }
        } else {
            let types = parse_signature(&signature)?;
            m.body = r.read_values(&types)?;
            if r.remaining() != 0 {
                return protocol("trailing bytes after body");
            }
        }
        Ok(m)
    }
}
