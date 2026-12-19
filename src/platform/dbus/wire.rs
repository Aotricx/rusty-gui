//! Marshalling and unmarshalling of D-Bus values.
use super::types::{Type, Value, parse_signature};
use super::{Result, protocol};

/// Largest array payload accepted (64 MiB, per the specification).
pub const MAX_ARRAY_BYTES: usize = 64 * 1024 * 1024;
/// Maximum combined container/variant nesting while reading.
const MAX_DEPTH: usize = 64;

/// Whether `path` is a syntactically valid D-Bus object path.
#[must_use]
pub fn valid_object_path(path: &str) -> bool {
    if path == "/" {
        return true;
    }
    let Some(rest) = path.strip_prefix('/') else {
        return false;
    };
    rest.split('/')
        .all(|e| !e.is_empty() && e.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

/// Little-endian marshaller. Alignment is relative to the start of [`Writer::buf`], so a
/// writer used for a message body must start at an 8-byte boundary of the message (it always
/// does, because the header is padded to 8).
#[derive(Debug, Default, Clone)]
pub struct Writer {
    /// Bytes written so far.
    pub buf: Vec<u8>,
}

impl Writer {
    /// Creates an empty writer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pads with zero bytes up to a multiple of `n` (a power of two).
    pub fn align(&mut self, n: usize) {
        while self.buf.len() % n != 0 {
            self.buf.push(0);
        }
    }

    /// Writes one byte.
    pub fn write_u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    /// Writes an aligned `u16`.
    pub fn write_u16(&mut self, v: u16) {
        self.align(2);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    /// Writes an aligned `u32`.
    pub fn write_u32(&mut self, v: u32) {
        self.align(4);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    /// Writes an aligned `u64`.
    pub fn write_u64(&mut self, v: u64) {
        self.align(8);
        self.buf.extend_from_slice(&v.to_le_bytes());
    }

    /// Writes a `s`/`o` payload: u32 length, bytes, NUL.
    pub fn write_string(&mut self, s: &str) -> Result<()> {
        if s.as_bytes().contains(&0) {
            return protocol("string contains NUL");
        }
        let len = u32::try_from(s.len()).or_else(|_| protocol("string too long"))?;
        self.write_u32(len);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
        Ok(())
    }

    /// Writes a `g` payload: u8 length, bytes, NUL. The signature is validated.
    pub fn write_signature(&mut self, s: &str) -> Result<()> {
        parse_signature(s)?;
        self.buf.push(s.len() as u8);
        self.buf.extend_from_slice(s.as_bytes());
        self.buf.push(0);
        Ok(())
    }

    /// Writes one value according to its own type.
    pub fn write_value(&mut self, value: &Value) -> Result<()> {
        match value {
            Value::Byte(v) => self.write_u8(*v),
            Value::Bool(v) => self.write_u32(u32::from(*v)),
            Value::Int16(v) => self.write_u16(*v as u16),
            Value::UInt16(v) => self.write_u16(*v),
            Value::Int32(v) => self.write_u32(*v as u32),
            Value::UInt32(v) | Value::UnixFd(v) => self.write_u32(*v),
            Value::Int64(v) => self.write_u64(*v as u64),
            Value::UInt64(v) => self.write_u64(*v),
            Value::Double(v) => self.write_u64(v.to_bits()),
            Value::Str(s) => self.write_string(s)?,
            Value::ObjectPath(s) => {
                if !valid_object_path(s) {
                    return protocol(format!("invalid object path {s:?}"));
                }
                self.write_string(s)?;
            }
            Value::Signature(s) => self.write_signature(s)?,
            Value::Variant(inner) => {
                self.write_signature(&inner.signature())?;
                self.write_value(inner)?;
            }
            Value::Struct(fields) => {
                if fields.is_empty() {
                    return protocol("empty struct");
                }
                self.align(8);
                for f in fields {
                    self.write_value(f)?;
                }
            }
            Value::DictEntry(e) => {
                self.align(8);
                self.write_value(&e.0)?;
                self.write_value(&e.1)?;
            }
            Value::Array(elem, items) => {
                self.write_u32(0);
                let len_at = self.buf.len() - 4;
                self.align(elem.alignment());
                let start = self.buf.len();
                for item in items {
                    if item.type_of() != *elem {
                        return protocol(format!(
                            "array element {} does not match declared {}",
                            item.signature(),
                            elem.signature()
                        ));
                    }
                    self.write_value(item)?;
                }
                let len = self.buf.len() - start;
                if len > MAX_ARRAY_BYTES {
                    return protocol("array exceeds 64 MiB");
                }
                self.buf[len_at..len_at + 4].copy_from_slice(&(len as u32).to_le_bytes());
            }
        }
        Ok(())
    }
}

/// Bounds-checked unmarshaller supporting both byte orders.
#[derive(Debug, Clone)]
pub struct Reader<'a> {
    data: &'a [u8],
    /// Current offset; alignment is computed relative to the start of `data`.
    pub pos: usize,
    big: bool,
}

impl<'a> Reader<'a> {
    /// Creates a reader over `data` with the given byte order.
    #[must_use]
    pub fn new(data: &'a [u8], big_endian: bool) -> Self {
        Self {
            data,
            pos: 0,
            big: big_endian,
        }
    }

    /// Bytes not yet consumed.
    #[must_use]
    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.pos.checked_add(n);
        match end.and_then(|e| self.data.get(self.pos..e)) {
            Some(slice) => {
                self.pos += n;
                Ok(slice)
            }
            None => protocol("unexpected end of data"),
        }
    }

    /// Skips padding up to a multiple of `n`.
    pub fn align(&mut self, n: usize) -> Result<()> {
        let pad = (n - self.pos % n) % n;
        let bytes = self.take(pad)?;
        if bytes.iter().any(|b| *b != 0) {
            return protocol("non-zero padding");
        }
        Ok(())
    }

    /// Reads one byte.
    pub fn read_u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    /// Reads an aligned `u16`.
    pub fn read_u16(&mut self) -> Result<u16> {
        self.align(2)?;
        let b: [u8; 2] = self
            .take(2)?
            .try_into()
            .or_else(|_| protocol("short read"))?;
        Ok(if self.big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    }
    /// Reads an aligned `u32`.
    pub fn read_u32(&mut self) -> Result<u32> {
        self.align(4)?;
        let b: [u8; 4] = self
            .take(4)?
            .try_into()
            .or_else(|_| protocol("short read"))?;
        Ok(if self.big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    }
    /// Reads an aligned `u64`.
    pub fn read_u64(&mut self) -> Result<u64> {
        self.align(8)?;
        let b: [u8; 8] = self
            .take(8)?
            .try_into()
            .or_else(|_| protocol("short read"))?;
        Ok(if self.big {
            u64::from_be_bytes(b)
        } else {
            u64::from_le_bytes(b)
        })
    }

    /// Reads a `s` payload.
    pub fn read_string(&mut self) -> Result<String> {
        let len = self.read_u32()? as usize;
        let bytes = self.take(len)?;
        if self.read_u8()? != 0 {
            return protocol("string not NUL terminated");
        }
        if bytes.contains(&0) {
            return protocol("string contains NUL");
        }
        String::from_utf8(bytes.to_vec()).or_else(|_| protocol("string is not UTF-8"))
    }

    /// Reads a `g` payload.
    pub fn read_signature(&mut self) -> Result<String> {
        let len = self.read_u8()? as usize;
        let bytes = self.take(len)?;
        if self.read_u8()? != 0 {
            return protocol("signature not NUL terminated");
        }
        let s = std::str::from_utf8(bytes).or_else(|_| protocol("signature is not UTF-8"))?;
        parse_signature(s)?;
        Ok(s.to_owned())
    }

    /// Reads one value of type `ty`.
    pub fn read_value(&mut self, ty: &Type) -> Result<Value> {
        self.read_depth(ty, 0)
    }

    /// Reads values for each type in `types`.
    pub fn read_values(&mut self, types: &[Type]) -> Result<Vec<Value>> {
        types.iter().map(|t| self.read_value(t)).collect()
    }

    fn read_depth(&mut self, ty: &Type, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return protocol("value nesting too deep");
        }
        Ok(match ty {
            Type::Byte => Value::Byte(self.read_u8()?),
            Type::Bool => match self.read_u32()? {
                0 => Value::Bool(false),
                1 => Value::Bool(true),
                _ => return protocol("boolean is neither 0 nor 1"),
            },
            Type::Int16 => Value::Int16(self.read_u16()? as i16),
            Type::UInt16 => Value::UInt16(self.read_u16()?),
            Type::Int32 => Value::Int32(self.read_u32()? as i32),
            Type::UInt32 => Value::UInt32(self.read_u32()?),
            Type::Int64 => Value::Int64(self.read_u64()? as i64),
            Type::UInt64 => Value::UInt64(self.read_u64()?),
            Type::UnixFd => Value::UnixFd(self.read_u32()?),
            Type::Double => Value::Double(f64::from_bits(self.read_u64()?)),
            Type::String => Value::Str(self.read_string()?),
            Type::ObjectPath => {
                let s = self.read_string()?;
                if !valid_object_path(&s) {
                    return protocol(format!("invalid object path {s:?}"));
                }
                Value::ObjectPath(s)
            }
            Type::Signature => Value::Signature(self.read_signature()?),
            Type::Variant => {
                let sig = self.read_signature()?;
                let inner = Type::parse(&sig)?;
                Value::Variant(Box::new(self.read_depth(&inner, depth + 1)?))
            }
            Type::Struct(fields) => {
                self.align(8)?;
                let mut out = Vec::with_capacity(fields.len());
                for f in fields {
                    out.push(self.read_depth(f, depth + 1)?);
                }
                Value::Struct(out)
            }
            Type::DictEntry(k, v) => {
                self.align(8)?;
                let key = self.read_depth(k, depth + 1)?;
                let val = self.read_depth(v, depth + 1)?;
                Value::DictEntry(Box::new((key, val)))
            }
            Type::Array(elem) => {
                let len = self.read_u32()? as usize;
                if len > MAX_ARRAY_BYTES {
                    return protocol("array exceeds 64 MiB");
                }
                self.align(elem.alignment())?;
                let end = match self.pos.checked_add(len) {
                    Some(e) if e <= self.data.len() => e,
                    _ => return protocol("array extends past end of data"),
                };
                let mut items = Vec::new();
                while self.pos < end {
                    let before = self.pos;
                    items.push(self.read_depth(elem, depth + 1)?);
                    if self.pos > end || self.pos == before {
                        return protocol("array element overruns array length");
                    }
                }
                Value::Array((**elem).clone(), items)
            }
        })
    }
}
