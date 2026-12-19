//! D-Bus type signatures and dynamically typed values.
use super::{Result, protocol};

/// Maximum signature length in bytes.
pub const MAX_SIGNATURE: usize = 255;
/// Maximum nesting of arrays and of structs (each) in a signature.
const MAX_NEST: usize = 32;

/// A single complete D-Bus type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    /// `y`
    Byte,
    /// `b`
    Bool,
    /// `n`
    Int16,
    /// `q`
    UInt16,
    /// `i`
    Int32,
    /// `u`
    UInt32,
    /// `x`
    Int64,
    /// `t`
    UInt64,
    /// `d`
    Double,
    /// `s`
    String,
    /// `o`
    ObjectPath,
    /// `g`
    Signature,
    /// `v`
    Variant,
    /// `h`
    UnixFd,
    /// `a<T>`
    Array(Box<Type>),
    /// `(...)`
    Struct(Vec<Type>),
    /// `{kv}`; only valid as an array element with a basic key type.
    DictEntry(Box<Type>, Box<Type>),
}

impl Type {
    /// Wire alignment in bytes.
    #[must_use]
    pub fn alignment(&self) -> usize {
        match self {
            Self::Byte | Self::Signature | Self::Variant => 1,
            Self::Int16 | Self::UInt16 => 2,
            Self::Bool
            | Self::Int32
            | Self::UInt32
            | Self::UnixFd
            | Self::String
            | Self::ObjectPath
            | Self::Array(_) => 4,
            Self::Int64 | Self::UInt64 | Self::Double | Self::Struct(_) | Self::DictEntry(..) => 8,
        }
    }

    /// Whether this is a fixed-size or string-like "basic" type (valid as a dict key).
    #[must_use]
    pub fn is_basic(&self) -> bool {
        !matches!(
            self,
            Self::Variant | Self::Array(_) | Self::Struct(_) | Self::DictEntry(..)
        )
    }

    fn push_signature(&self, out: &mut String) {
        match self {
            Self::Byte => out.push('y'),
            Self::Bool => out.push('b'),
            Self::Int16 => out.push('n'),
            Self::UInt16 => out.push('q'),
            Self::Int32 => out.push('i'),
            Self::UInt32 => out.push('u'),
            Self::Int64 => out.push('x'),
            Self::UInt64 => out.push('t'),
            Self::Double => out.push('d'),
            Self::String => out.push('s'),
            Self::ObjectPath => out.push('o'),
            Self::Signature => out.push('g'),
            Self::Variant => out.push('v'),
            Self::UnixFd => out.push('h'),
            Self::Array(inner) => {
                out.push('a');
                inner.push_signature(out);
            }
            Self::Struct(fields) => {
                out.push('(');
                for f in fields {
                    f.push_signature(out);
                }
                out.push(')');
            }
            Self::DictEntry(k, v) => {
                out.push('{');
                k.push_signature(out);
                v.push_signature(out);
                out.push('}');
            }
        }
    }

    /// The signature string of this type.
    #[must_use]
    pub fn signature(&self) -> String {
        let mut s = String::new();
        self.push_signature(&mut s);
        s
    }

    /// Parses exactly one complete type.
    pub fn parse(sig: &str) -> Result<Self> {
        let mut types = parse_signature(sig)?;
        if types.len() != 1 {
            return protocol(format!("expected one complete type, got {sig:?}"));
        }
        Ok(types.remove(0))
    }
}

/// Parses a signature into its sequence of complete types, validating nesting limits.
pub fn parse_signature(sig: &str) -> Result<Vec<Type>> {
    let bytes = sig.as_bytes();
    if bytes.len() > MAX_SIGNATURE {
        return protocol("signature longer than 255 bytes");
    }
    let mut pos = 0;
    let mut out = Vec::new();
    while pos < bytes.len() {
        out.push(parse_one(bytes, &mut pos, 0, 0)?);
    }
    Ok(out)
}

fn parse_one(b: &[u8], pos: &mut usize, arrays: usize, structs: usize) -> Result<Type> {
    let Some(&c) = b.get(*pos) else {
        return protocol("signature ends inside a container type");
    };
    *pos += 1;
    Ok(match c {
        b'y' => Type::Byte,
        b'b' => Type::Bool,
        b'n' => Type::Int16,
        b'q' => Type::UInt16,
        b'i' => Type::Int32,
        b'u' => Type::UInt32,
        b'x' => Type::Int64,
        b't' => Type::UInt64,
        b'd' => Type::Double,
        b's' => Type::String,
        b'o' => Type::ObjectPath,
        b'g' => Type::Signature,
        b'v' => Type::Variant,
        b'h' => Type::UnixFd,
        b'a' => {
            if arrays >= MAX_NEST {
                return protocol("array nesting deeper than 32");
            }
            if b.get(*pos) == Some(&b'{') {
                *pos += 1;
                if arrays + 1 > MAX_NEST || structs >= MAX_NEST {
                    return protocol("container nesting deeper than 32");
                }
                let key = parse_one(b, pos, arrays + 1, structs + 1)?;
                if !key.is_basic() {
                    return protocol("dict entry key must be a basic type");
                }
                let value = parse_one(b, pos, arrays + 1, structs + 1)?;
                if b.get(*pos) != Some(&b'}') {
                    return protocol("dict entry must have exactly two types");
                }
                *pos += 1;
                Type::Array(Box::new(Type::DictEntry(Box::new(key), Box::new(value))))
            } else {
                Type::Array(Box::new(parse_one(b, pos, arrays + 1, structs)?))
            }
        }
        b'(' => {
            if structs >= MAX_NEST {
                return protocol("struct nesting deeper than 32");
            }
            let mut fields = Vec::new();
            loop {
                match b.get(*pos) {
                    None => return protocol("unterminated struct"),
                    Some(b')') => {
                        *pos += 1;
                        break;
                    }
                    Some(_) => fields.push(parse_one(b, pos, arrays, structs + 1)?),
                }
            }
            if fields.is_empty() {
                return protocol("empty struct");
            }
            Type::Struct(fields)
        }
        other => return protocol(format!("invalid signature character {:?}", other as char)),
    })
}

/// A dynamically typed D-Bus value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `y`
    Byte(u8),
    /// `b`
    Bool(bool),
    /// `n`
    Int16(i16),
    /// `q`
    UInt16(u16),
    /// `i`
    Int32(i32),
    /// `u`
    UInt32(u32),
    /// `x`
    Int64(i64),
    /// `t`
    UInt64(u64),
    /// `d`
    Double(f64),
    /// `s`
    Str(String),
    /// `o`
    ObjectPath(String),
    /// `g`
    Signature(String),
    /// `v`
    Variant(Box<Value>),
    /// `h` (index into the out-of-band descriptor array)
    UnixFd(u32),
    /// `a<T>`; the element type is explicit so empty arrays keep their signature.
    Array(Type, Vec<Value>),
    /// `(...)`
    Struct(Vec<Value>),
    /// `{kv}`
    DictEntry(Box<(Value, Value)>),
}

impl Value {
    /// String value.
    #[must_use]
    pub fn string(s: impl Into<String>) -> Self {
        Self::Str(s.into())
    }
    /// Object path value (not validated until marshalled).
    #[must_use]
    pub fn path(s: impl Into<String>) -> Self {
        Self::ObjectPath(s.into())
    }
    /// Variant wrapping `inner`.
    #[must_use]
    pub fn variant(inner: Self) -> Self {
        Self::Variant(Box::new(inner))
    }
    /// An AT-SPI style object reference `(so)`.
    #[must_use]
    pub fn object_ref(bus_name: impl Into<String>, path: impl Into<String>) -> Self {
        Self::Struct(vec![Self::string(bus_name), Self::path(path)])
    }
    /// `as`
    #[must_use]
    pub fn string_array<I, S>(items: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::Array(Type::String, items.into_iter().map(Self::string).collect())
    }
    /// `a{kv}` from key/value pairs.
    #[must_use]
    pub fn dict(key: Type, value: Type, entries: Vec<(Self, Self)>) -> Self {
        Self::Array(
            Type::DictEntry(Box::new(key), Box::new(value)),
            entries
                .into_iter()
                .map(|e| Self::DictEntry(Box::new(e)))
                .collect(),
        )
    }

    /// The type of this value.
    #[must_use]
    pub fn type_of(&self) -> Type {
        match self {
            Self::Byte(_) => Type::Byte,
            Self::Bool(_) => Type::Bool,
            Self::Int16(_) => Type::Int16,
            Self::UInt16(_) => Type::UInt16,
            Self::Int32(_) => Type::Int32,
            Self::UInt32(_) => Type::UInt32,
            Self::Int64(_) => Type::Int64,
            Self::UInt64(_) => Type::UInt64,
            Self::Double(_) => Type::Double,
            Self::Str(_) => Type::String,
            Self::ObjectPath(_) => Type::ObjectPath,
            Self::Signature(_) => Type::Signature,
            Self::Variant(_) => Type::Variant,
            Self::UnixFd(_) => Type::UnixFd,
            Self::Array(t, _) => Type::Array(Box::new(t.clone())),
            Self::Struct(fields) => Type::Struct(fields.iter().map(Self::type_of).collect()),
            Self::DictEntry(e) => Type::DictEntry(Box::new(e.0.type_of()), Box::new(e.1.type_of())),
        }
    }

    /// Signature string of this value.
    #[must_use]
    pub fn signature(&self) -> String {
        self.type_of().signature()
    }

    /// Text of a string-like value.
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) | Self::ObjectPath(s) | Self::Signature(s) => Some(s),
            _ => None,
        }
    }
    /// Boolean value.
    #[must_use]
    pub fn as_bool(&self) -> Option<bool> {
        if let Self::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }
    /// Any integer value that fits an `i64`.
    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Self::Byte(v) => Some(v.into()),
            Self::Int16(v) => Some(v.into()),
            Self::UInt16(v) => Some(v.into()),
            Self::Int32(v) => Some(v.into()),
            Self::UInt32(v) | Self::UnixFd(v) => Some(v.into()),
            Self::Int64(v) => Some(v),
            Self::UInt64(v) => i64::try_from(v).ok(),
            _ => None,
        }
    }
    /// Signed 32-bit integer if the value is any integer in range.
    #[must_use]
    pub fn as_i32(&self) -> Option<i32> {
        self.as_i64().and_then(|v| i32::try_from(v).ok())
    }
    /// Unsigned 32-bit integer if the value is any integer in range.
    #[must_use]
    pub fn as_u32(&self) -> Option<u32> {
        self.as_i64().and_then(|v| u32::try_from(v).ok())
    }
    /// Floating point value (integers convert).
    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Double(d) => Some(*d),
            other => other.as_i64().map(|v| v as f64),
        }
    }
    /// Struct fields.
    #[must_use]
    pub fn as_struct(&self) -> Option<&[Self]> {
        if let Self::Struct(f) = self {
            Some(f)
        } else {
            None
        }
    }
    /// Array items.
    #[must_use]
    pub fn as_array(&self) -> Option<&[Self]> {
        if let Self::Array(_, items) = self {
            Some(items)
        } else {
            None
        }
    }
    /// The value inside a variant (or the value itself when not a variant).
    #[must_use]
    pub fn unwrap_variant(&self) -> &Self {
        match self {
            Self::Variant(inner) => inner.unwrap_variant(),
            other => other,
        }
    }
}
