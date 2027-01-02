//! The values a PDF file is made of, and reading them from bytes.
use std::collections::BTreeMap;
use std::sync::Arc;

/// Lists and dictionaries inside each other.
const MAX_DEPTH: usize = 64;

/// The number of an object and which edition of it.
pub(super) type Id = (u32, u16);

#[derive(Clone, Debug, Default)]
pub(super) enum Object {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Text(Arc<[u8]>),
    /// Without its slash. A byte is one character.
    Name(Arc<str>),
    List(Arc<Vec<Object>>),
    Dict(Arc<Dict>),
    Stream(Arc<Stream>),
    Ref(Id),
}

impl Object {
    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Int(v) => Some(*v as f64),
            Self::Real(v) => Some(*v),
            _ => None,
        }
    }
    pub fn int(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Real(v) => Some(*v as i64),
            _ => None,
        }
    }
    pub fn name(&self) -> Option<&str> {
        match self {
            Self::Name(v) => Some(v),
            _ => None,
        }
    }
    pub fn text(&self) -> Option<&[u8]> {
        match self {
            Self::Text(v) => Some(v),
            _ => None,
        }
    }
    pub fn list(&self) -> Option<&[Object]> {
        match self {
            Self::List(v) => Some(v),
            _ => None,
        }
    }
    /// The entries of a dictionary, or those in front of a stream.
    pub fn dict(&self) -> Option<&Dict> {
        match self {
            Self::Dict(v) => Some(v),
            Self::Stream(v) => Some(&v.dict),
            _ => None,
        }
    }
    pub fn stream(&self) -> Option<&Arc<Stream>> {
        match self {
            Self::Stream(v) => Some(v),
            _ => None,
        }
    }
    pub fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Dict(pub BTreeMap<Arc<str>, Object>);
impl Dict {
    /// What stands there, which can be a reference.
    pub fn raw(&self, key: &str) -> &Object {
        self.0.get(key).unwrap_or(&Object::Null)
    }
}

/// Bytes with a description. They are kept as the file has them.
#[derive(Clone, Debug)]
pub(super) struct Stream {
    pub dict: Dict,
    pub data: Bytes,
    /// Which object it is. Encrypted ones need it.
    pub id: Id,
}

/// A part of the file, or bytes of their own.
#[derive(Clone, Debug)]
pub(super) enum Bytes {
    File(usize, usize),
    Own(Arc<[u8]>),
}

pub(super) enum Token<'a> {
    Value(Object),
    Word(&'a [u8]),
}

pub(super) fn is_space(b: u8) -> bool {
    matches!(b, 0 | 9 | 10 | 12 | 13 | 32)
}
pub(super) fn is_mark(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}
fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|v| v as u8)
}

// Charge growth and the final shared copy before appending. A byte in a
// name can need two in UTF-8. Check the clock even for one long string.
fn room(len: usize, paid: &mut usize) -> bool {
    if len + 2 > *paid {
        let extra = (*paid).clamp(16, 4096);
        if !super::budget::token(0, extra * 2) {
            return false;
        }
        *paid += extra;
    }
    true
}

/// Reads values one after the other.
#[derive(Clone)]
pub(super) struct Lexer<'a> {
    pub data: &'a [u8],
    pub at: usize,
}
impl<'a> Lexer<'a> {
    pub fn new(data: &'a [u8], at: usize) -> Self {
        Self { data, at }
    }
    pub fn peek(&self) -> Option<u8> {
        self.data.get(self.at).copied()
    }
    pub fn skip(&mut self) {
        while let Some(b) = self.peek() {
            if b == b'%' {
                while self.peek().is_some_and(|b| b != 10 && b != 13) {
                    self.at += 1;
                }
            } else if is_space(b) {
                self.at += 1;
            } else {
                break;
            }
        }
    }
    /// Whether the next word is `word`, which is then behind.
    pub fn takes(&mut self, word: &[u8]) -> bool {
        self.skip();
        let yes = self
            .data
            .get(self.at..)
            .is_some_and(|rest| rest.starts_with(word));
        if yes {
            self.at += word.len();
        }
        yes
    }
    /// The next value or word. `refs` reads `4 0 R` as a reference, which pages do not have.
    pub fn next(&mut self, refs: bool) -> Option<Token<'a>> {
        self.token(refs, 0)
    }
    pub fn value(&mut self) -> Option<Object> {
        match self.next(true)? {
            Token::Value(v) => Some(v),
            Token::Word(_) => None,
        }
    }
    fn token(&mut self, refs: bool, depth: usize) -> Option<Token<'a>> {
        self.skip();
        let start = self.at;
        let first = self.peek()?;
        let container = first == b'[' || (first == b'<' && self.data.get(start + 1) == Some(&b'<'));
        if !super::budget::token(
            depth + usize::from(container),
            if refs || depth > 0 { 64 } else { 0 },
        ) {
            return None;
        }
        self.at += 1;
        let value = match first {
            b'/' => Object::Name(self.name()),
            b'(' => Object::Text(self.text()),
            b'<' if self.peek() == Some(b'<') => {
                self.at += 1;
                Object::Dict(Arc::new(self.dict(refs, depth)?))
            }
            b'<' => Object::Text(self.digits()),
            b'[' => {
                if depth >= MAX_DEPTH {
                    return None;
                }
                let mut list = Vec::new();
                loop {
                    self.skip();
                    match self.peek() {
                        None => break,
                        Some(b']') => {
                            self.at += 1;
                            break;
                        }
                        _ => {}
                    }
                    // A word has no place in a list. Leave it out and go on.
                    if let Token::Value(v) = self.token(refs, depth + 1)? {
                        list.push(v);
                    }
                }
                Object::List(Arc::new(list))
            }
            b'0'..=b'9' | b'+' | b'-' | b'.' => {
                self.at = start;
                let number = self.number();
                match number {
                    Object::Int(n) if refs && n >= 0 => self.reference(n).unwrap_or(number),
                    number => number,
                }
            }
            b'>' if self.peek() == Some(b'>') => {
                self.at += 1;
                return Some(Token::Word(b">>"));
            }
            b if is_mark(b) => return Some(Token::Word(&self.data[start..self.at])),
            _ => {
                while self.peek().is_some_and(|b| !is_space(b) && !is_mark(b)) {
                    self.at += 1;
                }
                match &self.data[start..self.at] {
                    b"true" => Object::Bool(true),
                    b"false" => Object::Bool(false),
                    b"null" => Object::Null,
                    word => return Some(Token::Word(word)),
                }
            }
        };
        Some(Token::Value(value))
    }
    fn reference(&mut self, number: i64) -> Option<Object> {
        let mut ahead = self.clone();
        ahead.skip();
        let from = ahead.at;
        while ahead.peek().is_some_and(|b| b.is_ascii_digit()) {
            ahead.at += 1;
        }
        let edition = std::str::from_utf8(ahead.data.get(from..ahead.at)?).ok()?;
        let edition: u16 = edition.parse().ok()?;
        ahead.skip();
        if ahead.peek() != Some(b'R') {
            return None;
        }
        ahead.at += 1;
        if ahead.peek().is_some_and(|b| !is_space(b) && !is_mark(b)) {
            return None;
        }
        self.at = ahead.at;
        Some(Object::Ref((u32::try_from(number).ok()?, edition)))
    }
    fn number(&mut self) -> Object {
        let start = self.at;
        let mut real = false;
        while let Some(b) = self.peek() {
            match b {
                b'0'..=b'9' => {}
                b'.' => real = true,
                b'+' | b'-' if self.at == start => {}
                // `--5` and `5-3` are mistakes of real programs. Readers take `-5` and `5`.
                b'-' => {}
                _ => break,
            }
            self.at += 1;
        }
        let text = std::str::from_utf8(&self.data[start..self.at]).unwrap_or("");
        let minus = text.starts_with('-');
        let text = text.trim_start_matches(['-', '+']);
        let text = text.split('-').next().unwrap_or("");
        if !real && text.len() < 18 {
            let v = text.parse::<i64>().unwrap_or(0);
            return Object::Int(if minus { -v } else { v });
        }
        let mut parts = text.splitn(3, '.');
        let whole = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");
        if !super::budget::token(0, text.len()) {
            return Object::Null;
        }
        let v = format!("0{whole}.{rest}0").parse::<f64>().unwrap_or(0.);
        Object::Real(if minus { -v } else { v })
    }
    fn name(&mut self) -> Arc<str> {
        let mut out = String::new();
        let mut paid = 0;
        while let Some(b) = self.peek() {
            if !room(out.len(), &mut paid) {
                break;
            }
            if is_space(b) || is_mark(b) {
                break;
            }
            self.at += 1;
            let code = self.data.get(self.at..self.at + 2).and_then(|two| {
                let both = (hex(two[0])?, hex(two[1])?);
                (b == b'#').then_some(both.0 << 4 | both.1)
            });
            if code.is_some() {
                self.at += 2;
            }
            out.push(char::from(code.unwrap_or(b)));
        }
        out.into()
    }
    fn text(&mut self) -> Arc<[u8]> {
        let mut out = Vec::new();
        let mut open = 1;
        let mut paid = 0;
        while let Some(b) = self.peek() {
            if !room(out.len(), &mut paid) {
                break;
            }
            self.at += 1;
            match b {
                b'(' => open += 1,
                b')' => {
                    open -= 1;
                    if open == 0 {
                        break;
                    }
                }
                b'\\' => {
                    let Some(c) = self.peek() else { break };
                    self.at += 1;
                    out.push(match c {
                        b'n' => 10,
                        b'r' => 13,
                        b't' => 9,
                        b'b' => 8,
                        b'f' => 12,
                        b'0'..=b'7' => {
                            let mut v = u32::from(c - b'0');
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => {
                                        v = v * 8 + u32::from(d - b'0');
                                        self.at += 1;
                                    }
                                    _ => break,
                                }
                            }
                            v as u8
                        }
                        // A line that goes on.
                        13 => {
                            if self.peek() == Some(10) {
                                self.at += 1;
                            }
                            continue;
                        }
                        10 => continue,
                        c => c,
                    });
                    continue;
                }
                13 => {
                    if self.peek() == Some(10) {
                        self.at += 1;
                    }
                    out.push(10);
                    continue;
                }
                _ => {}
            }
            out.push(b);
        }
        out.into()
    }
    fn digits(&mut self) -> Arc<[u8]> {
        let mut out = Vec::new();
        let mut half = None;
        let mut paid = 0;
        while let Some(b) = self.peek() {
            if !room(out.len(), &mut paid) {
                break;
            }
            self.at += 1;
            if b == b'>' {
                break;
            }
            if let Some(v) = hex(b) {
                match half.take() {
                    Some(high) => out.push(high << 4 | v),
                    None => half = Some(v),
                }
            }
        }
        if let Some(high) = half {
            out.push(high << 4);
        }
        out.into()
    }
    fn dict(&mut self, refs: bool, depth: usize) -> Option<Dict> {
        if depth >= MAX_DEPTH {
            return None;
        }
        let mut dict = Dict::default();
        while let Some(token) = self.token(refs, depth + 1) {
            let key = match token {
                Token::Value(Object::Name(key)) => key,
                Token::Word(b">>") => break,
                Token::Word(b"endobj" | b"stream") => {
                    self.at -= 6;
                    break;
                }
                _ => continue,
            };
            let before = self.at;
            match self.token(refs, depth + 1) {
                Some(Token::Value(v)) => {
                    dict.0.insert(key, v);
                }
                // A key without a value.
                Some(Token::Word(_)) => self.at = before,
                None => break,
            }
            // A word that is no value would be met again for ever.
            if self.at == before {
                let end = self.clone().takes(b">>");
                if !end {
                    self.token(refs, depth + 1);
                }
            }
        }
        Some(dict)
    }
}
