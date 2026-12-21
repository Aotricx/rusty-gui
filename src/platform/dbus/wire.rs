//! D-Bus message marshalling: values, headers, framing and address parsing.
//!
//! Pure and platform independent; the transport lives in [`super::Connection`].

use std::fmt;
use std::path::PathBuf;

/// Largest message this implementation will encode or accept (the spec allows 128 MiB).
///
/// Decoding has a second limit of 1,048,576 (`1 << 20`) values per message, header fields
/// included. Every element of a byte array (`ay`) is one [`Value`], many times the size of
/// its byte, so an incoming byte array of about 1 MiB or more is refused.
pub const MAX_MESSAGE_LEN: usize = 16 * 1024 * 1024;
const MAX_DEPTH: usize = 32;
/// Most values one decoded message may hold. A byte costs about 80 bytes once decoded, so
/// the size limit alone would let one message take over a gigabyte.
const MAX_VALUES: usize = 1 << 20;
/// The largest message the specification allows.
#[cfg(unix)]
const SPEC_MAX_MESSAGE_LEN: u64 = 128 * 1024 * 1024;

/// Failure marshalling or unmarshalling.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
    /// The input ended before the value did.
    Truncated,
    /// A type signature was malformed or unsupported.
    BadSignature(String),
    /// A value was out of range or inconsistent with its type.
    BadValue(&'static str),
    /// The message header or framing was invalid.
    BadMessage(&'static str),
    /// A length exceeded [`MAX_MESSAGE_LEN`] or the nesting limit.
    TooLarge,
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("truncated D-Bus message"),
            Self::BadSignature(s) => write!(f, "bad D-Bus signature {s:?}"),
            Self::BadValue(why) => write!(f, "bad D-Bus value: {why}"),
            Self::BadMessage(why) => write!(f, "bad D-Bus message: {why}"),
            Self::TooLarge => f.write_str("D-Bus message too large"),
        }
    }
}

impl std::error::Error for WireError {}

/// A D-Bus value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `y`
    Byte(u8),
    /// `b`
    Bool(bool),
    /// `n`
    I16(i16),
    /// `q`
    U16(u16),
    /// `i`
    I32(i32),
    /// `u`
    U32(u32),
    /// `x`
    I64(i64),
    /// `t`
    U64(u64),
    /// `d`
    F64(f64),
    /// `s`
    Str(String),
    /// `o`
    Path(String),
    /// `g`
    Sig(String),
    /// `v`
    Variant(Box<Value>),
    /// `a<elem>`; `elem` is the element signature so empty arrays stay typed.
    Array {
        /// Signature of one element.
        elem: String,
        /// The elements.
        items: Vec<Value>,
    },
    /// `(...)`
    Struct(Vec<Value>),
    /// `a{<key><value>}`
    Dict {
        /// Key signature (a basic type).
        key: String,
        /// Value signature.
        value: String,
        /// Entries in order.
        entries: Vec<(Value, Value)>,
    },
}

impl Value {
    /// A string value.
    #[must_use]
    pub fn str(s: impl Into<String>) -> Self {
        Self::Str(s.into())
    }
    /// An object path value.
    #[must_use]
    pub fn path(s: impl Into<String>) -> Self {
        Self::Path(s.into())
    }
    /// A signature value.
    #[must_use]
    pub fn sig(s: impl Into<String>) -> Self {
        Self::Sig(s.into())
    }
    /// A variant wrapping `v`.
    #[must_use]
    pub fn variant(v: Value) -> Self {
        Self::Variant(Box::new(v))
    }
    /// An array of `elem`-typed `items`.
    #[must_use]
    pub fn array(elem: impl Into<String>, items: Vec<Value>) -> Self {
        Self::Array {
            elem: elem.into(),
            items,
        }
    }
    /// An `ay` byte array. One of about 1 MiB or more can be sent but not decoded here: see
    /// [`MAX_MESSAGE_LEN`].
    #[must_use]
    pub fn byte_array(bytes: &[u8]) -> Self {
        Self::array("y", bytes.iter().copied().map(Value::Byte).collect())
    }
    /// An `a{kv}` dictionary.
    #[must_use]
    pub fn dict(
        key: impl Into<String>,
        value: impl Into<String>,
        entries: Vec<(Value, Value)>,
    ) -> Self {
        Self::Dict {
            key: key.into(),
            value: value.into(),
            entries,
        }
    }
    /// An `a{sv}` property dictionary.
    #[must_use]
    pub fn props(entries: Vec<(&str, Value)>) -> Self {
        Self::dict(
            "s",
            "v",
            entries
                .into_iter()
                .map(|(k, v)| (Value::str(k), Value::variant(v)))
                .collect(),
        )
    }

    /// This value's type signature.
    #[must_use]
    pub fn signature(&self) -> String {
        match self {
            Self::Byte(_) => "y".into(),
            Self::Bool(_) => "b".into(),
            Self::I16(_) => "n".into(),
            Self::U16(_) => "q".into(),
            Self::I32(_) => "i".into(),
            Self::U32(_) => "u".into(),
            Self::I64(_) => "x".into(),
            Self::U64(_) => "t".into(),
            Self::F64(_) => "d".into(),
            Self::Str(_) => "s".into(),
            Self::Path(_) => "o".into(),
            Self::Sig(_) => "g".into(),
            Self::Variant(_) => "v".into(),
            Self::Array { elem, .. } => format!("a{elem}"),
            Self::Struct(items) => {
                let inner: String = items.iter().map(Value::signature).collect();
                format!("({inner})")
            }
            Self::Dict { key, value, .. } => format!("a{{{key}{value}}}"),
        }
    }

    /// The string of an `s`, `o` or `g` value.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) | Self::Path(s) | Self::Sig(s) => Some(s),
            _ => None,
        }
    }
    /// The value of a `u`.
    #[must_use]
    pub fn as_u32(&self) -> Option<u32> {
        match self {
            Self::U32(v) => Some(*v),
            _ => None,
        }
    }
    /// The value of an `i`.
    #[must_use]
    pub fn as_i32(&self) -> Option<i32> {
        match self {
            Self::I32(v) => Some(*v),
            _ => None,
        }
    }
    /// The value of a `b`.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }
    /// The items of an array.
    #[must_use]
    pub fn as_array(&self) -> Option<&[Value]> {
        match self {
            Self::Array { items, .. } => Some(items),
            _ => None,
        }
    }
    /// The fields of a struct.
    #[must_use]
    pub fn as_struct(&self) -> Option<&[Value]> {
        match self {
            Self::Struct(items) => Some(items),
            _ => None,
        }
    }
    /// The entries of a dictionary.
    #[must_use]
    pub fn as_dict(&self) -> Option<&[(Value, Value)]> {
        match self {
            Self::Dict { entries, .. } => Some(entries),
            _ => None,
        }
    }
    /// The content of a variant.
    #[must_use]
    pub fn as_variant(&self) -> Option<&Value> {
        match self {
            Self::Variant(v) => Some(v),
            _ => None,
        }
    }
    /// The bytes of an `ay`.
    #[must_use]
    pub fn as_bytes(&self) -> Option<Vec<u8>> {
        match self {
            Self::Array { items, .. } => items
                .iter()
                .map(|v| match v {
                    Value::Byte(b) => Some(*b),
                    _ => None,
                })
                .collect(),
            _ => None,
        }
    }
    /// Looks up `key` in an `a{sv}` (or any string-keyed) dictionary, unwrapping a variant.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        let (_, v) = self
            .as_dict()?
            .iter()
            .find(|(k, _)| k.as_str() == Some(key))?;
        Some(v.as_variant().unwrap_or(v))
    }
}

// ---------------------------------------------------------------------------------------
// Types parsed from signatures (decoding is signature driven).

#[derive(Debug, Clone, PartialEq)]
enum Type {
    Basic(u8),
    Variant,
    Array(Box<Type>),
    Struct(Vec<Type>),
    Entry(Box<Type>, Box<Type>),
}

impl Type {
    fn alignment(&self) -> usize {
        match self {
            Self::Basic(c) => match c {
                b'y' | b'g' => 1,
                b'n' | b'q' => 2,
                b'x' | b't' | b'd' => 8,
                _ => 4,
            },
            Self::Variant => 1,
            Self::Array(_) => 4,
            Self::Struct(_) | Self::Entry(..) => 8,
        }
    }

    fn signature(&self) -> String {
        match self {
            Self::Basic(c) => (*c as char).to_string(),
            Self::Variant => "v".into(),
            Self::Array(e) => format!("a{}", e.signature()),
            Self::Struct(items) => {
                format!(
                    "({})",
                    items.iter().map(Type::signature).collect::<String>()
                )
            }
            Self::Entry(k, v) => format!("{{{}{}}}", k.signature(), v.signature()),
        }
    }
}

fn parse_types(sig: &str) -> Result<Vec<Type>, WireError> {
    let bytes = sig.as_bytes();
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < bytes.len() {
        out.push(parse_one(bytes, &mut pos, 0, sig)?);
    }
    Ok(out)
}

fn parse_one(b: &[u8], pos: &mut usize, depth: usize, whole: &str) -> Result<Type, WireError> {
    let bad = || WireError::BadSignature(whole.to_string());
    if depth > MAX_DEPTH {
        return Err(WireError::TooLarge);
    }
    let c = *b.get(*pos).ok_or_else(bad)?;
    *pos += 1;
    match c {
        b'y' | b'b' | b'n' | b'q' | b'i' | b'u' | b'x' | b't' | b'd' | b's' | b'o' | b'g' => {
            Ok(Type::Basic(c))
        }
        // A file descriptor is an index into descriptors this client never receives.
        b'h' => Ok(Type::Basic(b'u')),
        b'v' => Ok(Type::Variant),
        b'a' => {
            let elem = if b.get(*pos) == Some(&b'{') {
                *pos += 1;
                let k = parse_one(b, pos, depth + 1, whole)?;
                if !matches!(k, Type::Basic(_)) {
                    return Err(bad());
                }
                let v = parse_one(b, pos, depth + 1, whole)?;
                if b.get(*pos) != Some(&b'}') {
                    return Err(bad());
                }
                *pos += 1;
                Type::Entry(Box::new(k), Box::new(v))
            } else {
                parse_one(b, pos, depth + 1, whole)?
            };
            Ok(Type::Array(Box::new(elem)))
        }
        b'(' => {
            let mut items = Vec::new();
            while b.get(*pos) != Some(&b')') {
                if *pos >= b.len() {
                    return Err(bad());
                }
                items.push(parse_one(b, pos, depth + 1, whole)?);
            }
            *pos += 1;
            if items.is_empty() {
                return Err(bad());
            }
            Ok(Type::Struct(items))
        }
        _ => Err(bad()),
    }
}

fn single_type(sig: &str) -> Result<Type, WireError> {
    let mut types = parse_types(sig)?;
    if types.len() == 1 {
        Ok(types.remove(0))
    } else {
        Err(WireError::BadSignature(sig.to_string()))
    }
}

// ---------------------------------------------------------------------------------------
// Encoding

struct Encoder {
    buf: Vec<u8>,
    depth: usize,
}

impl Encoder {
    fn align(&mut self, n: usize) {
        while self.buf.len() % n != 0 {
            self.buf.push(0);
        }
    }
    fn u32(&mut self, v: u32) {
        self.align(4);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn string(&mut self, s: &str) -> Result<(), WireError> {
        if s.contains('\0') {
            return Err(WireError::BadValue("string contains NUL"));
        }
        self.u32(u32::try_from(s.len()).map_err(|_| WireError::TooLarge)?);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
        Ok(())
    }
    fn signature_str(&mut self, s: &str) -> Result<(), WireError> {
        if s.len() > 255 {
            return Err(WireError::BadSignature(s.to_string()));
        }
        parse_types(s)?;
        self.buf.push(s.len() as u8);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
        Ok(())
    }

    fn value(&mut self, v: &Value) -> Result<(), WireError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH * 2 || self.buf.len() > MAX_MESSAGE_LEN {
            return Err(WireError::TooLarge);
        }
        let result = self.value_inner(v);
        self.depth -= 1;
        result
    }

    fn value_inner(&mut self, v: &Value) -> Result<(), WireError> {
        match v {
            Value::Byte(b) => self.buf.push(*b),
            Value::Bool(b) => self.u32(u32::from(*b)),
            Value::I16(x) => {
                self.align(2);
                self.buf.extend_from_slice(&x.to_le_bytes());
            }
            Value::U16(x) => {
                self.align(2);
                self.buf.extend_from_slice(&x.to_le_bytes());
            }
            Value::I32(x) => {
                self.align(4);
                self.buf.extend_from_slice(&x.to_le_bytes());
            }
            Value::U32(x) => self.u32(*x),
            Value::I64(x) => {
                self.align(8);
                self.buf.extend_from_slice(&x.to_le_bytes());
            }
            Value::U64(x) => {
                self.align(8);
                self.buf.extend_from_slice(&x.to_le_bytes());
            }
            Value::F64(x) => {
                self.align(8);
                self.buf.extend_from_slice(&x.to_le_bytes());
            }
            Value::Str(s) => self.string(s)?,
            Value::Path(p) => {
                if !valid_object_path(p) {
                    return Err(WireError::BadValue("invalid object path"));
                }
                self.string(p)?;
            }
            Value::Sig(s) => self.signature_str(s)?,
            Value::Variant(inner) => {
                self.signature_str(&inner.signature())?;
                self.value(inner)?;
            }
            Value::Array { elem, items } => {
                let ty = single_type(elem)?;
                self.array(&ty, items.iter().map(|i| (i, None)), elem)?;
            }
            Value::Struct(items) => {
                if items.is_empty() {
                    return Err(WireError::BadValue("empty struct"));
                }
                self.align(8);
                for item in items {
                    self.value(item)?;
                }
            }
            Value::Dict {
                key,
                value,
                entries,
            } => {
                let k = single_type(key)?;
                if !matches!(k, Type::Basic(_)) {
                    return Err(WireError::BadSignature(key.clone()));
                }
                let val = single_type(value)?;
                let entry = Type::Entry(Box::new(k), Box::new(val));
                self.array(
                    &entry,
                    entries.iter().map(|(a, b)| (a, Some(b))),
                    &entry.signature(),
                )?;
            }
        }
        Ok(())
    }

    fn array<'a>(
        &mut self,
        elem: &Type,
        items: impl Iterator<Item = (&'a Value, Option<&'a Value>)>,
        elem_sig: &str,
    ) -> Result<(), WireError> {
        self.align(4);
        let len_at = self.buf.len();
        self.buf.extend_from_slice(&[0; 4]);
        self.align(elem.alignment());
        let start = self.buf.len();
        for (first, second) in items {
            match second {
                None => {
                    if first.signature() != elem_sig {
                        return Err(WireError::BadValue("array element has the wrong type"));
                    }
                    self.value(first)?;
                }
                Some(second) => {
                    let Type::Entry(k, v) = elem else {
                        return Err(WireError::BadValue("dict entry in a non-dict array"));
                    };
                    if first.signature() != k.signature() || second.signature() != v.signature() {
                        return Err(WireError::BadValue("dict entry has the wrong type"));
                    }
                    self.align(8);
                    self.value(first)?;
                    self.value(second)?;
                }
            }
        }
        let len = self.buf.len() - start;
        if len > MAX_MESSAGE_LEN {
            return Err(WireError::TooLarge);
        }
        self.buf[len_at..len_at + 4].copy_from_slice(&(len as u32).to_le_bytes());
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------
// Decoding

struct Decoder<'a> {
    buf: &'a [u8],
    pos: usize,
    big: bool,
    /// Values decoded so far.
    values: usize,
}

impl<'a> Decoder<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        let end = self.pos.checked_add(n).ok_or(WireError::Truncated)?;
        let slice = self.buf.get(self.pos..end).ok_or(WireError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }
    fn align(&mut self, n: usize) -> Result<(), WireError> {
        let next = self.pos.div_ceil(n) * n;
        let pad = self.take(next - self.pos)?;
        if pad.iter().any(|&b| b != 0) {
            return Err(WireError::BadValue("non-zero padding"));
        }
        Ok(())
    }
    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], WireError> {
        self.align(N)?;
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        if self.big {
            out.reverse();
        }
        Ok(out)
    }
    fn u32(&mut self) -> Result<u32, WireError> {
        Ok(u32::from_le_bytes(self.fixed::<4>()?))
    }
    fn string(&mut self) -> Result<String, WireError> {
        let len = self.u32()? as usize;
        if len > MAX_MESSAGE_LEN {
            return Err(WireError::TooLarge);
        }
        let bytes = self.take(len)?;
        if self.take(1)? != [0] {
            return Err(WireError::BadValue("string is not NUL terminated"));
        }
        let s = std::str::from_utf8(bytes).map_err(|_| WireError::BadValue("invalid UTF-8"))?;
        if s.contains('\0') {
            return Err(WireError::BadValue("string contains NUL"));
        }
        Ok(s.to_string())
    }
    fn signature(&mut self) -> Result<String, WireError> {
        let len = usize::from(self.take(1)?[0]);
        let bytes = self.take(len)?;
        if self.take(1)? != [0] {
            return Err(WireError::BadValue("signature is not NUL terminated"));
        }
        let s = std::str::from_utf8(bytes).map_err(|_| WireError::BadValue("invalid UTF-8"))?;
        parse_types(s)?;
        Ok(s.to_string())
    }

    fn value(&mut self, ty: &Type, depth: usize) -> Result<Value, WireError> {
        self.values += 1;
        if depth > MAX_DEPTH * 2 || self.values > MAX_VALUES {
            return Err(WireError::TooLarge);
        }
        Ok(match ty {
            Type::Basic(c) => match c {
                b'y' => Value::Byte(self.take(1)?[0]),
                b'b' => match self.u32()? {
                    0 => Value::Bool(false),
                    1 => Value::Bool(true),
                    _ => return Err(WireError::BadValue("boolean is not 0 or 1")),
                },
                b'n' => Value::I16(i16::from_le_bytes(self.fixed::<2>()?)),
                b'q' => Value::U16(u16::from_le_bytes(self.fixed::<2>()?)),
                b'i' => Value::I32(i32::from_le_bytes(self.fixed::<4>()?)),
                b'u' => Value::U32(self.u32()?),
                b'x' => Value::I64(i64::from_le_bytes(self.fixed::<8>()?)),
                b't' => Value::U64(u64::from_le_bytes(self.fixed::<8>()?)),
                b'd' => Value::F64(f64::from_le_bytes(self.fixed::<8>()?)),
                b's' => Value::Str(self.string()?),
                b'o' => {
                    let p = self.string()?;
                    if !valid_object_path(&p) {
                        return Err(WireError::BadValue("invalid object path"));
                    }
                    Value::Path(p)
                }
                _ => Value::Sig(self.signature()?),
            },
            Type::Variant => {
                let sig = self.signature()?;
                let inner = single_type(&sig)?;
                Value::Variant(Box::new(self.value(&inner, depth + 1)?))
            }
            Type::Struct(items) => {
                self.align(8)?;
                let mut out = Vec::with_capacity(items.len());
                for t in items {
                    out.push(self.value(t, depth + 1)?);
                }
                Value::Struct(out)
            }
            Type::Entry(..) => return Err(WireError::BadSignature(ty.signature())),
            Type::Array(elem) => {
                let len = self.u32()? as usize;
                if len > MAX_MESSAGE_LEN {
                    return Err(WireError::TooLarge);
                }
                self.align(elem.alignment())?;
                let end = self.pos.checked_add(len).ok_or(WireError::Truncated)?;
                if end > self.buf.len() {
                    return Err(WireError::Truncated);
                }
                if let Type::Entry(k, v) = &**elem {
                    let mut entries = Vec::new();
                    while self.pos < end {
                        self.align(8)?;
                        let key = self.value(k, depth + 1)?;
                        let val = self.value(v, depth + 1)?;
                        entries.push((key, val));
                    }
                    if self.pos != end {
                        return Err(WireError::BadValue("array length mismatch"));
                    }
                    Value::Dict {
                        key: k.signature(),
                        value: v.signature(),
                        entries,
                    }
                } else {
                    let mut items = Vec::new();
                    while self.pos < end {
                        items.push(self.value(elem, depth + 1)?);
                    }
                    if self.pos != end {
                        return Err(WireError::BadValue("array length mismatch"));
                    }
                    Value::Array {
                        elem: elem.signature(),
                        items,
                    }
                }
            }
        })
    }
}

// ---------------------------------------------------------------------------------------
// Messages

/// The four message kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageType {
    /// A method call.
    MethodCall = 1,
    /// A successful method reply.
    MethodReturn = 2,
    /// An error reply.
    Error = 3,
    /// A broadcast signal.
    Signal = 4,
}

/// `NO_REPLY_EXPECTED` header flag.
pub const FLAG_NO_REPLY: u8 = 1;

/// One D-Bus message.
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// Message kind.
    pub kind: MessageType,
    /// Header flags (see [`FLAG_NO_REPLY`]).
    pub flags: u8,
    /// Sender-assigned serial; a Unix `Connection` fills it when sending.
    pub serial: u32,
    /// Object path (calls and signals).
    pub path: Option<String>,
    /// Interface (optional for calls, required for signals).
    pub interface: Option<String>,
    /// Method or signal name.
    pub member: Option<String>,
    /// Error name (errors).
    pub error_name: Option<String>,
    /// Serial of the call being answered (returns and errors).
    pub reply_serial: Option<u32>,
    /// Destination bus name.
    pub destination: Option<String>,
    /// Sender's unique name (filled by the bus).
    pub sender: Option<String>,
    /// Body arguments.
    pub body: Vec<Value>,
}

impl Message {
    fn empty(kind: MessageType) -> Self {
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
            body: Vec::new(),
        }
    }

    /// A method call to `destination`.
    #[must_use]
    pub fn method_call(destination: &str, path: &str, interface: &str, member: &str) -> Self {
        Self {
            destination: Some(destination.into()),
            path: Some(path.into()),
            interface: Some(interface.into()),
            member: Some(member.into()),
            ..Self::empty(MessageType::MethodCall)
        }
    }

    /// A signal.
    #[must_use]
    pub fn signal(path: &str, interface: &str, member: &str) -> Self {
        Self {
            path: Some(path.into()),
            interface: Some(interface.into()),
            member: Some(member.into()),
            ..Self::empty(MessageType::Signal)
        }
    }

    /// A successful reply to `call`.
    #[must_use]
    pub fn method_return(call: &Message, body: Vec<Value>) -> Self {
        Self {
            reply_serial: Some(call.serial),
            destination: call.sender.clone(),
            flags: FLAG_NO_REPLY,
            body,
            ..Self::empty(MessageType::MethodReturn)
        }
    }

    /// An error reply to `call`.
    #[must_use]
    pub fn error_reply(call: &Message, name: &str, text: &str) -> Self {
        Self {
            error_name: Some(name.into()),
            reply_serial: Some(call.serial),
            destination: call.sender.clone(),
            flags: FLAG_NO_REPLY,
            body: vec![Value::str(text)],
            ..Self::empty(MessageType::Error)
        }
    }

    /// Replaces the body.
    #[must_use]
    pub fn with_body(mut self, body: Vec<Value>) -> Self {
        self.body = body;
        self
    }

    /// Sets the destination.
    #[must_use]
    pub fn to(mut self, destination: &str) -> Self {
        self.destination = Some(destination.into());
        self
    }

    /// The concatenated signature of the body.
    #[must_use]
    pub fn body_signature(&self) -> String {
        self.body.iter().map(Value::signature).collect()
    }

    /// Marshals the message (little endian). `serial` must be non-zero.
    ///
    /// # Errors
    /// [`WireError`] for invalid names, NUL bytes, type mismatches or oversize bodies.
    pub fn encode(&self) -> Result<Vec<u8>, WireError> {
        if self.serial == 0 {
            return Err(WireError::BadMessage("serial must be non-zero"));
        }
        let mut body = Encoder {
            buf: Vec::new(),
            depth: 0,
        };
        for v in &self.body {
            body.value(v)?;
        }
        let body = body.buf;
        if body.len() > MAX_MESSAGE_LEN {
            return Err(WireError::TooLarge);
        }

        let mut fields: Vec<Value> = Vec::new();
        let mut field = |code: u8, v: Value| {
            fields.push(Value::Struct(vec![Value::Byte(code), Value::variant(v)]));
        };
        if let Some(p) = &self.path {
            field(1, Value::path(p.clone()));
        }
        if let Some(d) = &self.destination {
            field(6, Value::str(d.clone()));
        }
        if let Some(i) = &self.interface {
            field(2, Value::str(i.clone()));
        }
        if let Some(m) = &self.member {
            field(3, Value::str(m.clone()));
        }
        if let Some(e) = &self.error_name {
            field(4, Value::str(e.clone()));
        }
        if let Some(r) = self.reply_serial {
            field(5, Value::U32(r));
        }
        if let Some(s) = &self.sender {
            field(7, Value::str(s.clone()));
        }
        if !body.is_empty() || !self.body.is_empty() {
            field(8, Value::sig(self.body_signature()));
        }
        match self.kind {
            MessageType::MethodCall if self.path.is_none() || self.member.is_none() => {
                return Err(WireError::BadMessage("method call needs a path and member"));
            }
            MessageType::Signal
                if self.path.is_none() || self.interface.is_none() || self.member.is_none() =>
            {
                return Err(WireError::BadMessage(
                    "signal needs path, interface and member",
                ));
            }
            MessageType::Error if self.error_name.is_none() || self.reply_serial.is_none() => {
                return Err(WireError::BadMessage("error needs a name and reply serial"));
            }
            MessageType::MethodReturn if self.reply_serial.is_none() => {
                return Err(WireError::BadMessage("return needs a reply serial"));
            }
            _ => {}
        }

        let mut enc = Encoder {
            buf: Vec::new(),
            depth: 0,
        };
        enc.buf
            .extend_from_slice(&[b'l', self.kind as u8, self.flags, 1]);
        enc.buf
            .extend_from_slice(&(body.len() as u32).to_le_bytes());
        enc.buf.extend_from_slice(&self.serial.to_le_bytes());
        enc.value(&Value::array("(yv)", fields))?;
        enc.align(8);
        enc.buf.extend_from_slice(&body);
        if enc.buf.len() > MAX_MESSAGE_LEN {
            return Err(WireError::TooLarge);
        }
        Ok(enc.buf)
    }

    /// The frame length of a message over [`MAX_MESSAGE_LEN`] that the specification
    /// still allows, so that it can be read past. `None` for anything else.
    #[cfg(unix)]
    pub(super) fn skippable_len(prefix: &[u8; 16]) -> Option<u64> {
        let big = match prefix[0] {
            b'l' => false,
            b'B' => true,
            _ => return None,
        };
        let rd = |at: usize| {
            let b = [prefix[at], prefix[at + 1], prefix[at + 2], prefix[at + 3]];
            u64::from(if big {
                u32::from_be_bytes(b)
            } else {
                u32::from_le_bytes(b)
            })
        };
        let total = (16 + rd(12)).div_ceil(8) * 8 + rd(4);
        (prefix[3] == 1 && total <= SPEC_MAX_MESSAGE_LEN).then_some(total)
    }

    /// Given the first 16 bytes of a message, the total length of its frame.
    ///
    /// # Errors
    /// [`WireError::BadMessage`] for an unknown endianness byte or protocol version,
    /// [`WireError::TooLarge`] past [`MAX_MESSAGE_LEN`].
    pub fn frame_len(prefix: &[u8]) -> Result<usize, WireError> {
        if prefix.len() < 16 {
            return Err(WireError::Truncated);
        }
        let big = match prefix[0] {
            b'l' => false,
            b'B' => true,
            _ => return Err(WireError::BadMessage("unknown endianness")),
        };
        if prefix[3] != 1 {
            return Err(WireError::BadMessage("unsupported protocol version"));
        }
        let rd = |at: usize| {
            let b = [prefix[at], prefix[at + 1], prefix[at + 2], prefix[at + 3]];
            if big {
                u32::from_be_bytes(b)
            } else {
                u32::from_le_bytes(b)
            }
        };
        let body = rd(4) as usize;
        let fields = rd(12) as usize;
        let total = (16usize.saturating_add(fields)).div_ceil(8) * 8 + body;
        if total > MAX_MESSAGE_LEN || fields > MAX_MESSAGE_LEN {
            return Err(WireError::TooLarge);
        }
        Ok(total)
    }

    /// Unmarshals one message from the start of `bytes`; returns it and the bytes used.
    ///
    /// # Errors
    /// [`WireError`] for anything malformed; never panics. [`WireError::TooLarge`] also
    /// for more than 1,048,576 values, which a byte array of about 1 MiB reaches.
    pub fn decode(bytes: &[u8]) -> Result<(Message, usize), WireError> {
        let total = Self::frame_len(bytes.get(..16).ok_or(WireError::Truncated)?)?;
        let frame = bytes.get(..total).ok_or(WireError::Truncated)?;
        let big = frame[0] == b'B';
        let kind = match frame[1] {
            1 => MessageType::MethodCall,
            2 => MessageType::MethodReturn,
            3 => MessageType::Error,
            4 => MessageType::Signal,
            _ => return Err(WireError::BadMessage("unknown message type")),
        };
        let rd = |at: usize| {
            let b = [frame[at], frame[at + 1], frame[at + 2], frame[at + 3]];
            if big {
                u32::from_be_bytes(b)
            } else {
                u32::from_le_bytes(b)
            }
        };
        let body_len = rd(4) as usize;
        let serial = rd(8);
        if serial == 0 {
            return Err(WireError::BadMessage("zero serial"));
        }
        let mut dec = Decoder {
            buf: frame,
            pos: 12,
            big,
            values: 0,
        };
        let fields = dec.value(&single_type("a(yv)")?, 0)?;
        dec.align(8)?;
        let body_start = dec.pos;
        if body_start + body_len != total {
            return Err(WireError::BadMessage("body length mismatch"));
        }

        let mut m = Message::empty(kind);
        m.flags = frame[2];
        m.serial = serial;
        let mut signature = String::new();
        for entry in fields.as_array().unwrap_or_default() {
            let Some([Value::Byte(code), Value::Variant(v)]) = entry.as_struct() else {
                return Err(WireError::BadMessage("bad header field"));
            };
            let text = || {
                v.as_str()
                    .map(str::to_string)
                    .ok_or(WireError::BadMessage("header field has the wrong type"))
            };
            match code {
                1 => m.path = Some(text()?),
                2 => m.interface = Some(text()?),
                3 => m.member = Some(text()?),
                4 => m.error_name = Some(text()?),
                5 => {
                    m.reply_serial = Some(
                        v.as_u32()
                            .ok_or(WireError::BadMessage("reply serial is not a u32"))?,
                    );
                }
                6 => m.destination = Some(text()?),
                7 => m.sender = Some(text()?),
                8 => signature = text()?,
                _ => {} // unknown fields (including UNIX_FDS) are ignored
            }
        }
        let valid = match kind {
            MessageType::MethodCall => m.path.is_some() && m.member.is_some(),
            MessageType::Signal => m.path.is_some() && m.interface.is_some() && m.member.is_some(),
            MessageType::Error => m.error_name.is_some() && m.reply_serial.is_some(),
            MessageType::MethodReturn => m.reply_serial.is_some(),
        };
        if !valid {
            return Err(WireError::BadMessage("missing required header field"));
        }
        dec.pos = body_start;
        for ty in parse_types(&signature)? {
            m.body.push(dec.value(&ty, 0)?);
        }
        if dec.pos != total {
            return Err(WireError::BadMessage("trailing bytes in body"));
        }
        Ok((m, total))
    }
}

/// Whether `p` is a valid D-Bus object path.
#[must_use]
pub fn valid_object_path(p: &str) -> bool {
    if p == "/" {
        return true;
    }
    p.starts_with('/')
        && !p.ends_with('/')
        && p[1..].split('/').all(|seg| {
            !seg.is_empty() && seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        })
}

/// One alternative of a bus address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BusAddress {
    /// A filesystem Unix socket.
    Path(PathBuf),
    /// A Linux abstract-namespace Unix socket.
    Abstract(String),
}

/// Parses a `DBUS_SESSION_BUS_ADDRESS`-style string, keeping the `unix:` alternatives with
/// a `path=` or `abstract=` key (`%xx` escapes decoded) in order.
#[must_use]
pub fn parse_address(address: &str) -> Vec<BusAddress> {
    let unescape = |s: &str| -> Option<String> {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                let hex = s.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
        String::from_utf8(out).ok()
    };
    address
        .split(';')
        .filter_map(|alt| {
            let rest = alt.strip_prefix("unix:")?;
            for kv in rest.split(',') {
                if let Some(v) = kv.strip_prefix("path=") {
                    return unescape(v).map(|p| BusAddress::Path(PathBuf::from(p)));
                }
                if let Some(v) = kv.strip_prefix("abstract=") {
                    return unescape(v).map(BusAddress::Abstract);
                }
            }
            None
        })
        .collect()
}
