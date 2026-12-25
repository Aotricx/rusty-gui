//! Type 1 fonts, the oldest kind inside documents. A glyph is a small encrypted program.
use super::names;
use super::object::{Lexer, Object, Token, is_space};
use crate::cff::{Step, standard_name};
use std::collections::HashMap;

const MAX_GLYPHS: usize = 1 << 14;
const MAX_STEPS: usize = 1 << 16;
const MAX_DEPTH: usize = 10;

pub(super) struct Type1 {
    /// Names with their programs, in the order of the file.
    glyphs: Vec<(String, Vec<u8>)>,
    places: HashMap<String, u16>,
    calls: HashMap<usize, Vec<u8>>,
    pub codes: Option<HashMap<u8, String>>,
    pub matrix: [f32; 6],
}

fn decrypt(data: &[u8], mut key: u16, skip: usize) -> Vec<u8> {
    let plain = data.iter().map(|&c| {
        let b = c ^ (key >> 8) as u8;
        key = (u16::from(c).wrapping_add(key))
            .wrapping_mul(52845)
            .wrapping_add(22719);
        b
    });
    let mut out: Vec<u8> = plain.collect();
    out.drain(..skip.min(out.len()));
    out
}

/// The parts of a file for old printers, one after the other.
fn joined(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = data;
    while let [0x80, kind @ (1 | 2), a, b, c, d, more @ ..] = rest {
        let _ = kind;
        let len = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
        let len = len.min(more.len());
        out.extend_from_slice(&more[..len]);
        rest = &more[len..];
    }
    if out.is_empty() { data.to_vec() } else { out }
}

impl Type1 {
    pub fn read(data: &[u8]) -> Option<Self> {
        let data = joined(data);
        let split = data.windows(5).position(|w| w == b"eexec")?;
        let (clear, rest) = (&data[..split], &data[split + 5..]);
        let start = rest.iter().take_while(|b| is_space(**b)).count();
        let rest = &rest[start..];
        let digits = rest.len() >= 4 && rest[..4].iter().all(u8::is_ascii_hexdigit);
        let hidden = if digits {
            let digits = rest.iter().filter_map(|b| (*b as char).to_digit(16));
            let digits: Vec<u8> = digits.map(|v| v as u8).collect();
            let bytes: Vec<u8> = digits.chunks_exact(2).map(|c| c[0] << 4 | c[1]).collect();
            decrypt(&bytes, 55665, 4)
        } else {
            decrypt(rest, 55665, 4)
        };
        let mut font = Self {
            glyphs: Vec::new(),
            places: HashMap::new(),
            calls: HashMap::new(),
            codes: None,
            matrix: [0.001, 0., 0., 0.001, 0., 0.],
        };
        font.clear(clear);
        font.hidden(&hidden);
        (!font.glyphs.is_empty()).then_some(font)
    }
    fn clear(&mut self, data: &[u8]) {
        let find = |what: &[u8]| {
            let at = data.windows(what.len()).position(|w| w == what)?;
            Some(Lexer::new(data, at + what.len()))
        };
        if let Some(mut lexer) = find(b"/FontMatrix") {
            let numbers: Option<Vec<f32>> = lexer.value().and_then(|v| {
                let list = v.list()?.iter();
                list.map(|v| v.number().map(|v| v as f32)).collect()
            });
            if let Some(Ok(matrix)) = numbers.map(<[f32; 6]>::try_from) {
                if matrix[0] != 0. {
                    self.matrix = matrix;
                }
            }
        }
        let Some(mut lexer) = find(b"/Encoding") else {
            return;
        };
        if lexer.takes(b"StandardEncoding") {
            return;
        }
        // `dup 65 /A put`, once for each.
        let mut codes = HashMap::new();
        let mut code = None;
        while let Some(token) = lexer.next(false) {
            match token {
                Token::Value(Object::Int(n)) => code = u8::try_from(n).ok(),
                Token::Value(Object::Name(name)) => {
                    if let Some(code) = code.take() {
                        codes.insert(code, name.to_string());
                    }
                }
                Token::Word(b"def" | b"readonly") => break,
                _ => {}
            }
        }
        self.codes = Some(codes);
    }
    fn hidden(&mut self, data: &[u8]) {
        let mut lexer = Lexer::new(data, 0);
        let mut fill = 4;
        // The numbers just before, and the name when one stood in front of them.
        let (mut name, mut numbers): (Option<String>, Vec<i64>) = (None, Vec::new());
        let mut inside = false;
        while let Some(token) = lexer.next(false) {
            match token {
                Token::Value(Object::Name(n)) => {
                    match &*n {
                        "Subrs" => inside = true,
                        "CharStrings" => {
                            inside = true;
                            // A second list belongs to another size of the font.
                            if !self.glyphs.is_empty() {
                                return;
                            }
                        }
                        _ => {}
                    }
                    name = Some(n.to_string());
                    numbers.clear();
                }
                Token::Value(Object::Int(n)) => numbers.push(n),
                Token::Word(word) => {
                    if name.as_deref() == Some("lenIV") {
                        if let Some(n) = numbers.first() {
                            fill = usize::try_from(*n).unwrap_or(usize::MAX);
                        }
                    }
                    let program = |lexer: &mut Lexer<'_>, len: i64| {
                        let from = lexer.at + 1;
                        let to = from.checked_add(usize::try_from(len).ok()?)?;
                        let bytes = data.get(from..to)?;
                        lexer.at = to;
                        Some(if fill == usize::MAX {
                            bytes.to_vec()
                        } else {
                            decrypt(bytes, 4330, fill)
                        })
                    };
                    let plain = matches!(
                        word,
                        b"array" | b"dict" | b"dup" | b"def" | b"begin" | b"put" | b"ND" | b"NP"
                    );
                    if inside && !plain {
                        match (name.as_deref(), numbers.as_slice()) {
                            (Some("Subrs") | None, [n, len]) => {
                                if let Some(p) = program(&mut lexer, *len) {
                                    self.calls.insert(*n as usize, p);
                                }
                            }
                            (Some(own), [len]) if own != "Subrs" => {
                                let own = own.to_owned();
                                if let Some(p) = program(&mut lexer, *len) {
                                    if self.glyphs.len() < MAX_GLYPHS {
                                        let at = self.glyphs.len() as u16;
                                        self.places.entry(own.clone()).or_insert(at);
                                        self.glyphs.push((own, p));
                                    }
                                }
                                name = None;
                            }
                            _ => {}
                        }
                    }
                    numbers.clear();
                }
                Token::Value(_) => numbers.clear(),
            }
        }
    }
    pub fn glyph(&self, name: &str) -> Option<u16> {
        self.places.get(name).copied()
    }
    /// The outline, and how wide the glyph is.
    pub fn draw(&self, glyph: u16) -> (Vec<Step>, f32) {
        let mut pen = Pen::default();
        if let Some((_, program)) = self.glyphs.get(usize::from(glyph)) {
            let _ = self.run(&mut pen, program, 0);
        }
        (pen.path, pen.width)
    }
    /// `None` when the program ends or makes no sense.
    fn run(&self, pen: &mut Pen, program: &[u8], depth: usize) -> Option<()> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut at = 0;
        while let Some(&byte) = program.get(at) {
            pen.steps += 1;
            if pen.steps > MAX_STEPS {
                return None;
            }
            at += 1;
            let next = |n: usize| program.get(at + n).copied().map(f32::from);
            let number = match byte {
                32..=246 => f32::from(byte) - 139.,
                247..=250 => {
                    let v = (f32::from(byte) - 247.) * 256. + next(0)? + 108.;
                    at += 1;
                    v
                }
                251..=254 => {
                    let v = -(f32::from(byte) - 251.) * 256. - next(0)? - 108.;
                    at += 1;
                    v
                }
                255 => {
                    let b = program.get(at..at + 4)?;
                    at += 4;
                    i32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f32
                }
                10 => {
                    let n = pen.stack.pop()? as usize;
                    self.run(pen, self.calls.get(&n)?, depth + 1)?;
                    continue;
                }
                11 => return Some(()),
                12 => {
                    at += 1;
                    self.escape(pen, *program.get(at - 1)?, depth)?;
                    continue;
                }
                14 => return None,
                _ => {
                    pen.operator(byte)?;
                    continue;
                }
            };
            pen.stack.push(number);
        }
        Some(())
    }
    fn escape(&self, pen: &mut Pen, operator: u8, depth: usize) -> Option<()> {
        match operator {
            12 => {
                let by = pen.stack.pop()?;
                let v = pen.stack.pop()?;
                pen.stack.push(v / by);
            }
            16 => {
                let which = pen.stack.pop()?;
                let count = pen.stack.pop()?.max(0.) as usize;
                let from = pen.stack.len().checked_sub(count)?;
                pen.given = pen.stack.split_off(from);
                match which as i32 {
                    1 => pen.bend = Some(Vec::new()),
                    2 => {
                        let at = pen.at;
                        pen.bend.as_mut()?.push(at);
                    }
                    0 => {
                        let p = pen.bend.take()?;
                        let p: &[(f32, f32); 7] = p.first_chunk()?;
                        for c in [[p[1], p[2], p[3]], [p[4], p[5], p[6]]] {
                            let [a, b, c] = c;
                            pen.path.push(Step::Curve([a.0, a.1, b.0, b.1, c.0, c.1]));
                        }
                    }
                    _ => {}
                }
            }
            17 => {
                let v = pen.given.pop().unwrap_or(0.);
                pen.stack.push(v);
            }
            6 => {
                let v: [f32; 5] = *pen.stack.last_chunk()?;
                pen.stack.clear();
                let of = |code: f32| {
                    let name = names::standard(standard_name(code as u8))?;
                    self.glyphs.get(usize::from(self.glyph(name)?))
                };
                let (base, accent) = (of(v[3])?, of(v[4])?);
                if depth > 0 {
                    return None;
                }
                let (left, width) = (pen.left, pen.width);
                let mut one = Pen::default();
                let _ = self.run(&mut one, &base.1, depth + 1);
                let mut other = Pen::default();
                let _ = self.run(&mut other, &accent.1, depth + 1);
                let (dx, dy) = (left + v[1] - v[0], v[2]);
                pen.path = one.path;
                pen.path.extend(other.path.iter().map(|s| match *s {
                    Step::Move(x, y) => Step::Move(x + dx, y + dy),
                    Step::Line(x, y) => Step::Line(x + dx, y + dy),
                    Step::Curve([a, b, c, d, x, y]) => {
                        Step::Curve([a + dx, b + dy, c + dx, d + dy, x + dx, y + dy])
                    }
                }));
                pen.width = width;
                return None;
            }
            7 => {
                let v: [f32; 4] = *pen.stack.first_chunk()?;
                pen.at = (v[0], v[1]);
                (pen.left, pen.width) = (v[0], v[2]);
                pen.stack.clear();
            }
            _ => pen.stack.clear(),
        }
        Some(())
    }
}

#[derive(Default)]
struct Pen {
    stack: Vec<f32>,
    given: Vec<f32>,
    path: Vec<Step>,
    at: (f32, f32),
    left: f32,
    width: f32,
    /// The points of two flat curves, which are written as moves.
    bend: Option<Vec<(f32, f32)>>,
    steps: usize,
}
impl Pen {
    fn go(&mut self, dx: f32, dy: f32) {
        self.at = (self.at.0 + dx, self.at.1 + dy);
        if self.bend.is_none() {
            self.path.push(Step::Move(self.at.0, self.at.1));
        }
    }
    fn line(&mut self, dx: f32, dy: f32) {
        self.at = (self.at.0 + dx, self.at.1 + dy);
        self.path.push(Step::Line(self.at.0, self.at.1));
    }
    fn curve(&mut self, d: [f32; 6]) {
        let a = (self.at.0 + d[0], self.at.1 + d[1]);
        let b = (a.0 + d[2], a.1 + d[3]);
        self.at = (b.0 + d[4], b.1 + d[5]);
        self.path
            .push(Step::Curve([a.0, a.1, b.0, b.1, self.at.0, self.at.1]));
    }
    fn operator(&mut self, operator: u8) -> Option<()> {
        let v = std::mem::take(&mut self.stack);
        let two = || v.first_chunk::<2>().copied();
        let four = || v.first_chunk::<4>().copied();
        match operator {
            13 => {
                let [left, width] = two()?;
                self.at = (left, 0.);
                (self.left, self.width) = (left, width);
            }
            21 => {
                // Whatever is left over from a call stands in front.
                let [dx, dy] = *v.last_chunk::<2>()?;
                self.go(dx, dy);
            }
            22 => self.go(*v.last()?, 0.),
            4 => self.go(0., *v.last()?),
            5 => {
                let [dx, dy] = two()?;
                self.line(dx, dy);
            }
            6 => self.line(*v.first()?, 0.),
            7 => self.line(0., *v.first()?),
            8 => self.curve(*v.first_chunk()?),
            30 => {
                let [a, b, c, d] = four()?;
                self.curve([0., a, b, c, d, 0.]);
            }
            31 => {
                let [a, b, c, d] = four()?;
                self.curve([a, 0., b, c, 0., d]);
            }
            _ => {}
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encrypt(data: &[u8], mut key: u16) -> Vec<u8> {
        let all = [&[0; 4], data].concat();
        all.iter()
            .map(|b| {
                let c = b ^ (key >> 8) as u8;
                key = (u16::from(c).wrapping_add(key))
                    .wrapping_mul(52845)
                    .wrapping_add(22719);
                c
            })
            .collect()
    }

    #[test]
    fn a_font_draws_its_letters_and_their_accents() {
        let n = |v: i32| (v + 139) as u8;
        // A square of 50, and one of 10 that the accented letter puts on top of it.
        let square = |side: i32| {
            let s = [n(0), n(100), 13, n(5), n(0), 21, n(side), 6, n(side), 7];
            [&s[..], &[n(-side), 6, 9, 14]].concat()
        };
        let both = [n(5), n(100), 13, n(5), n(20), n(60), n(65), n(96), 12, 6];
        let mut hidden =
            b"dup /Private 8 dict dup begin /lenIV 4 def /CharStrings 3 dict dup begin\n".to_vec();
        for (name, program) in [
            ("A", square(50)),
            ("quoteleft", square(10)),
            ("Aq", both.to_vec()),
        ] {
            let program = encrypt(&program, 4330);
            hidden.extend(format!("/{name} {} RD ", program.len()).bytes());
            hidden.extend(program);
            hidden.extend(b" ND\n");
        }
        hidden.extend(b"end");
        let mut file = b"%!PS\n/FontMatrix [0.002 0 0 0.002 0 0] readonly def /Encoding 256 array\ndup 65 /Aq put readonly def currentfile eexec\n".to_vec();
        file.extend(encrypt(&hidden, 55665));
        let font = Type1::read(&file).expect("font");
        assert_eq!(font.matrix[0], 0.002);
        assert_eq!(
            font.codes
                .as_ref()
                .and_then(|c| c.get(&65))
                .map(String::as_str),
            Some("Aq")
        );
        let (path, width) = font.draw(font.glyph("Aq").expect("glyph"));
        assert_eq!(width, 100.);
        assert_eq!(path[0], Step::Move(5., 0.));
        assert_eq!(path[4], Step::Move(25., 60.));
        assert_eq!(path.len(), 8);
        // Nothing a file says may stop the program.
        for end in 0..file.len() {
            if let Some(font) = Type1::read(&file[..end]) {
                font.draw(0);
            }
        }
    }
}
