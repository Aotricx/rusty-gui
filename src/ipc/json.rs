//! RFC 8259 JSON with ordered objects and finite binary64 numbers.
use super::IpcError;

/// Maximum simultaneous open objects and arrays accepted by the parser.
pub const MAX_JSON_DEPTH: usize = 128;
/// Maximum values in one parsed text, so that a few bytes of input cannot each cost many
/// times their size in memory.
pub const MAX_JSON_VALUES: usize = 1 << 21;

/// A JSON value. Object order and repeated keys are retained.
/// Use strings for integer identifiers beyond binary64's safe integer range.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    /// JSON null.
    Null,
    /// Boolean literal.
    Bool(bool),
    /// Binary64 number.
    Number(f64),
    /// Unicode string.
    String(String),
    /// Ordered sequence.
    Array(Vec<JsonValue>),
    /// Members in insertion order.
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    /// Borrows the contents of a string.
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s),
            _ => None,
        }
    }
    /// Returns a numeric value without coercion.
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            _ => None,
        }
    }
    /// Returns an integer only for integral, in-range numbers.
    pub fn as_i64(&self) -> Option<i64> {
        let n = self.as_f64()?;
        (n.fract() == 0. && n >= i64::MIN as f64 && n < -(i64::MIN as f64)).then_some(n as i64)
    }
    /// Returns a boolean without coercion.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }
    /// Borrows the elements of an array.
    pub fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(a) => Some(a),
            _ => None,
        }
    }
    /// Finds the first member named `key`.
    pub fn get(&self, key: &str) -> Option<&Self> {
        let Self::Object(obj) = self else { return None };
        obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    /// Borrows a zero-based array element.
    pub fn index(&self, index: usize) -> Option<&Self> {
        self.as_array()?.get(index)
    }
}

/// Parses one complete JSON text, rejecting unpaired surrogates, binary64
/// overflow, trailing input, nesting deeper than [`MAX_JSON_DEPTH`] and more than
/// [`MAX_JSON_VALUES`] values.
pub fn parse_json(input: &str) -> Result<JsonValue, IpcError> {
    let mut p = Parser {
        input,
        pos: 0,
        values: 0,
    };
    let value = p.value(0)?;
    p.space();
    if p.pos != input.len() {
        return Err(p.error());
    }
    Ok(value)
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
    values: usize,
}
impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.input.as_bytes().get(self.pos).copied()
    }
    fn error(&self) -> IpcError {
        IpcError::Json(self.pos)
    }
    fn take(&mut self, byte: u8) -> bool {
        if self.peek() != Some(byte) {
            return false;
        }
        self.pos += 1;
        true
    }
    fn require(&mut self, byte: u8) -> Result<(), IpcError> {
        if self.take(byte) {
            Ok(())
        } else {
            Err(self.error())
        }
    }
    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }
    fn value(&mut self, depth: usize) -> Result<JsonValue, IpcError> {
        self.space();
        self.values += 1;
        if self.values > MAX_JSON_VALUES {
            return Err(IpcError::Limit("JSON values"));
        }
        match self.peek() {
            Some(b'[' | b'{') if depth >= MAX_JSON_DEPTH => Err(IpcError::Limit("JSON depth")),
            Some(b'[') => {
                self.pos += 1;
                self.space();
                let mut items = vec![];
                if !self.take(b']') {
                    loop {
                        items.push(self.value(depth + 1)?);
                        self.space();
                        if self.take(b']') {
                            break;
                        }
                        self.require(b',')?;
                    }
                }
                Ok(JsonValue::Array(items))
            }
            Some(b'{') => {
                self.pos += 1;
                self.space();
                let mut items = vec![];
                if !self.take(b'}') {
                    loop {
                        self.space();
                        let key = self.string()?;
                        self.space();
                        self.require(b':')?;
                        items.push((key, self.value(depth + 1)?));
                        self.space();
                        if self.take(b'}') {
                            break;
                        }
                        self.require(b',')?;
                    }
                }
                Ok(JsonValue::Object(items))
            }
            Some(b'"') => self.string().map(JsonValue::String),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ => {
                for (word, val) in [
                    ("true", JsonValue::Bool(true)),
                    ("false", JsonValue::Bool(false)),
                    ("null", JsonValue::Null),
                ] {
                    if self.input[self.pos..].starts_with(word) {
                        self.pos += word.len();
                        return Ok(val);
                    }
                }
                Err(self.error())
            }
        }
    }
    fn digits(&mut self) -> Result<(), IpcError> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if start == self.pos {
            return Err(self.error());
        }
        Ok(())
    }
    fn number(&mut self) -> Result<JsonValue, IpcError> {
        let start = self.pos;
        self.take(b'-');
        if !self.take(b'0') {
            self.digits()?;
        }
        if self.take(b'.') {
            self.digits()?;
        }
        if self.take(b'e') || self.take(b'E') {
            if !self.take(b'-') {
                self.take(b'+');
            }
            self.digits()?;
        }
        let n = self.input[start..self.pos]
            .parse::<f64>()
            .map_err(|_| self.error())?;
        if !n.is_finite() {
            return Err(self.error());
        }
        Ok(JsonValue::Number(n))
    }
    fn hex(&mut self) -> Result<u32, IpcError> {
        let mut code = 0;
        for _ in 0..4 {
            let digit = self
                .peek()
                .and_then(|b| (b as char).to_digit(16))
                .ok_or_else(|| self.error())?;
            code = code * 16 + digit;
            self.pos += 1;
        }
        Ok(code)
    }
    fn unicode(&mut self) -> Result<char, IpcError> {
        let mut code = self.hex()?;
        if (0xd800..=0xdbff).contains(&code) {
            self.require(b'\\')?;
            self.require(b'u')?;
            let low = self.hex()?;
            if !(0xdc00..=0xdfff).contains(&low) {
                return Err(self.error());
            }
            code = 0x10000 + ((code - 0xd800) << 10) + (low - 0xdc00);
        }
        char::from_u32(code).ok_or_else(|| self.error())
    }
    fn string(&mut self) -> Result<String, IpcError> {
        self.require(b'"')?;
        let mut out = String::new();
        loop {
            let start = self.pos;
            // Scan raw UTF-8 until an ASCII delimiter, always a character boundary.
            while matches!(self.peek(),Some(b) if b>=32 && b!=b'"' && b!=b'\\') {
                self.pos += 1;
            }
            out.push_str(&self.input[start..self.pos]);
            if self.take(b'"') {
                return Ok(out);
            }
            self.require(b'\\')?;
            let escape = self.peek().ok_or_else(|| self.error())?;
            self.pos += 1;
            out.push(match escape {
                b'"' | b'\\' | b'/' => escape as char,
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => self.unicode()?,
                _ => return Err(self.error()),
            });
        }
    }
}

/// Serializes compact JSON. Manually constructed non-finite numbers become null.
pub fn to_json_string(value: &JsonValue) -> String {
    serialize(value, false)
}
/// Serializes JSON with two spaces per level and the same number policy as [`to_json_string`].
pub fn to_json_pretty(value: &JsonValue) -> String {
    serialize(value, true)
}

fn serialize(value: &JsonValue, pretty: bool) -> String {
    let mut encoder = Encoder {
        out: String::new(),
        pretty,
        limit: None,
    };
    // Only bounded encoders can fail.
    let _ = encoder.value(value, 0);
    encoder.out
}

// RPC uses the same encoder, with finite numbers and a strict budget. Keep
// the buffer local until validation finishes so errors cannot split a frame.
pub(super) struct Encoder {
    out: String,
    pretty: bool,
    limit: Option<usize>,
}

impl Encoder {
    pub(super) fn bounded(limit: usize) -> Self {
        Self {
            out: String::new(),
            pretty: false,
            limit: Some(limit),
        }
    }
    pub(super) fn finish(self) -> String {
        self.out
    }

    pub(super) fn raw(&mut self, s: &str) -> Result<(), IpcError> {
        if self
            .limit
            .is_some_and(|limit| s.len() > limit - self.out.len())
        {
            return Err(IpcError::Limit("JSON-RPC line"));
        }
        self.out.push_str(s);
        Ok(())
    }

    pub(super) fn quote(&mut self, s: &str) -> Result<(), IpcError> {
        self.raw("\"")?;
        let mut start = 0;
        for (i, b) in s.bytes().enumerate() {
            if b >= 32 && b != b'"' && b != b'\\' {
                continue;
            }
            self.raw(&s[start..i])?;
            match b {
                b'"' => self.raw("\\\"")?,
                b'\\' => self.raw("\\\\")?,
                b'\n' => self.raw("\\n")?,
                b'\r' => self.raw("\\r")?,
                b'\t' => self.raw("\\t")?,
                8 => self.raw("\\b")?,
                12 => self.raw("\\f")?,
                _ => self.raw(&format!("\\u{b:04x}"))?,
            }
            start = i + 1;
        }
        self.raw(&s[start..])?;
        self.raw("\"")
    }

    fn indent(&mut self, depth: usize) {
        if self.pretty {
            self.out.push('\n');
            self.out.extend(std::iter::repeat_n(' ', depth * 2));
        }
    }

    fn members<'a>(
        &mut self,
        items: impl Iterator<Item = (Option<&'a str>, &'a JsonValue)>,
        depth: usize,
    ) -> Result<(), IpcError> {
        if self.limit.is_some() && depth >= MAX_JSON_DEPTH {
            return Err(IpcError::Limit("JSON depth"));
        }
        let mut first = true;
        for (key, value) in items {
            if !first {
                self.raw(",")?;
            }
            first = false;
            self.indent(depth + 1);
            if let Some(key) = key {
                self.quote(key)?;
                self.raw(if self.pretty { ": " } else { ":" })?;
            }
            self.value(value, depth + 1)?;
        }
        if !first {
            self.indent(depth);
        }
        Ok(())
    }

    pub(super) fn value(&mut self, value: &JsonValue, depth: usize) -> Result<(), IpcError> {
        match value {
            JsonValue::Null => self.raw("null"),
            JsonValue::Bool(b) => self.raw(if *b { "true" } else { "false" }),
            JsonValue::Number(n) if n.is_finite() => {
                let s = format!("{n:?}");
                self.raw(s.strip_suffix(".0").unwrap_or(&s))
            }
            JsonValue::Number(_) if self.limit.is_some() => {
                Err(IpcError::Protocol("non-finite JSON-RPC number"))
            }
            JsonValue::Number(_) => self.raw("null"),
            JsonValue::String(s) => self.quote(s),
            JsonValue::Array(a) => {
                self.raw("[")?;
                self.members(a.iter().map(|v| (None, v)), depth)?;
                self.raw("]")
            }
            JsonValue::Object(o) => {
                self.raw("{")?;
                self.members(o.iter().map(|(key, v)| (Some(key.as_str()), v)), depth)?;
                self.raw("}")
            }
        }
    }
}
