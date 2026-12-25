//! The fonts of a document: which glyph each code draws, how wide it is and what it says.
use super::cmap::Map;
use super::file::File;
use super::function::numbers;
use super::names::{self, Encoding};
use super::object::{Dict, Object, Stream};
use super::system::{self, Face};
use super::type1::Type1;
use crate::cff::{Naming, Outlines, Step, standard_name};
use crate::ttf::TrueTypeFont;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

/// Glyphs whose outlines are kept.
const KEPT: usize = 8192;

/// One character of a text on a page.
pub(super) struct Char {
    /// How far the next one is, in parts of the font size.
    pub advance: f64,
    /// For writing that goes down: how far the glyph stands left of and under the line.
    pub from: [f64; 2],
    pub text: String,
    /// The space of one byte, which takes the distance between words.
    pub space: bool,
    pub glyph: Glyph,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Glyph {
    None,
    Id(u16),
    /// Drawn with a font of the computer, because the document has none.
    Host(char),
    /// A little page of its own.
    Page(u8),
}

/// What is drawn for a glyph, in parts of the font size.
#[derive(Clone)]
pub(super) enum Shape {
    Outline(Arc<Vec<Step>>),
    /// Only where the computer gives no outlines, as in a browser.
    /// Only browsers give letters this way.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    Mask(Arc<Mask>),
}
pub(super) struct Mask {
    pub width: usize,
    pub height: usize,
    /// Where the picture lies: left, top, and the size of a pixel.
    pub place: [f32; 3],
    pub data: Vec<u8>,
}

enum Program {
    TrueType(Box<TrueTypeFont>),
    Compact {
        data: Vec<u8>,
        outlines: Box<Outlines>,
        naming: Box<Naming>,
    },
    Type1(Box<Type1>),
    Host(Face),
}

pub(super) struct Pages {
    pub procedures: Dict,
    pub matrix: [f64; 6],
    pub resources: Object,
    names: Vec<Option<String>>,
}
impl Pages {
    pub fn of(&self, code: u8) -> Option<&Object> {
        let name = self.names[usize::from(code)].as_deref()?;
        Some(self.procedures.raw(name)).filter(|o| !o.is_null())
    }
}

struct Wide {
    map: Map,
    /// From character codes to Unicode, for the maps that begin with `Uni`.
    unicode: bool,
    /// The glyph of each number of the collection, when they are not the same.
    glyphs: Option<Vec<u8>>,
    order: HashMap<u16, u16>,
    widths: HashMap<u32, f32>,
    width: f32,
    down: HashMap<u32, [f32; 3]>,
    down_default: [f32; 2],
}

pub(super) struct Font {
    program: Program,
    /// For fonts with one byte for each character.
    glyphs: Vec<Glyph>,
    texts: Vec<String>,
    widths: Vec<Option<f32>>,
    wide: Option<Box<Wide>>,
    says: Option<Map>,
    pub pages: Option<Pages>,
    drawn: Mutex<HashMap<Glyph, Option<Shape>>>,
    /// The top and bottom of a line, in parts of the font size.
    pub height: [f64; 2],
}

fn stream_of(file: &File, dict: &Dict, key: &str) -> Option<Arc<Stream>> {
    file.entry(dict, key).stream().cloned()
}

impl Font {
    pub fn read(file: &File, dict: &Dict) -> Self {
        let kind = file.entry(dict, "Subtype");
        let below = file.entry(dict, "DescendantFonts");
        let below = below.list().and_then(|l| l.first()).map(|d| file.get(d));
        let child = below.as_ref().and_then(Object::dict);
        let wide = kind.name() == Some("Type0") || child.is_some();
        let own = child.unwrap_or(dict);
        let about = file.entry(own, "FontDescriptor");
        let empty = Dict::default();
        let about = about.dict().unwrap_or(&empty);
        let name = file.entry(own, "BaseFont");
        let name = name.name().unwrap_or("").to_owned();
        let flags = file.entry(about, "Flags").int().unwrap_or(0);
        let mut program = Self::program(file, about);
        if program.is_none() {
            let heavy = file.entry(about, "FontWeight").number().unwrap_or(400.) >= 600.;
            program = Some(Program::Host(Face::new(&name, flags, heavy)));
        }
        let says = stream_of(file, dict, "ToUnicode").map(|s| Map::read(&file.data_of(&s)));
        let line = |key: &str, or: f64| {
            let v = file.entry(about, key).number().unwrap_or(0.).abs() / 1000.;
            if (0.05..2.).contains(&v) { v } else { or }
        };
        let mut font = Self {
            program: program.unwrap_or(Program::Host(Face::new("", 0, false))),
            glyphs: Vec::new(),
            texts: Vec::new(),
            widths: Vec::new(),
            wide: None,
            says,
            pages: None,
            drawn: Mutex::default(),
            height: [line("Ascent", 0.9), -line("Descent", 0.22)],
        };
        if wide {
            font.wide = Some(Box::new(Self::wide(file, dict, own, &font.program)));
        } else {
            font.narrow(file, dict, about, &name, flags, kind.name());
        }
        font
    }

    fn program(file: &File, about: &Dict) -> Option<Program> {
        let stream = ["FontFile2", "FontFile3", "FontFile"]
            .iter()
            .find_map(|key| stream_of(file, about, key))?;
        let data = file.data_of(&stream);
        // The entry says one thing and the bytes sometimes another. The bytes are right.
        match data.get(..4)? {
            [0, 1, 0, 0] | b"true" | b"ttcf" => {
                TrueTypeFont::embedded(data).map(|f| Program::TrueType(Box::new(f)))
            }
            b"OTTO" => {
                let font = TrueTypeFont::embedded(data)?;
                let (data, at) = font.table_at(b"CFF ")?;
                Self::compact(data.get(at..)?.to_vec())
            }
            [1, 0 | 1, ..] => Self::compact(data),
            _ => Type1::read(&data).map(|f| Program::Type1(Box::new(f))),
        }
    }
    fn compact(data: Vec<u8>) -> Option<Program> {
        Some(Program::Compact {
            outlines: Box::new(Outlines::new(&data, 0)?),
            naming: Box::new(Naming::read(&data, 0)?),
            data,
        })
    }

    fn narrow(
        &mut self,
        file: &File,
        dict: &Dict,
        about: &Dict,
        name: &str,
        flags: i64,
        kind: Option<&str>,
    ) {
        let entry = file.entry(dict, "Encoding");
        let named = |o: &Object| match o.name()? {
            "WinAnsiEncoding" => Some(Encoding::Win),
            "MacRomanEncoding" => Some(Encoding::Mac),
            "StandardEncoding" => Some(Encoding::Standard),
            _ => None,
        };
        let changes = entry.dict();
        let base =
            named(&entry).or_else(|| changes.and_then(|d| named(&file.entry(d, "BaseEncoding"))));
        let symbols = flags & 4 != 0;
        let host = matches!(self.program, Program::Host(_));
        let plain = if name.contains("Dingbats") {
            Encoding::Dingbats
        } else if name.contains("Symbol") && host {
            Encoding::Symbol
        } else {
            base.unwrap_or(if kind == Some("TrueType") && !symbols {
                Encoding::Win
            } else {
                Encoding::Standard
            })
        };
        // The font's own encoding counts where the document says nothing.
        let mut own: Vec<Option<String>> = vec![None; 256];
        if base.is_none() {
            match &self.program {
                Program::Type1(font) => {
                    for (code, name) in font.codes.iter().flatten() {
                        own[usize::from(*code)] = Some(name.clone());
                    }
                }
                Program::Compact { data, naming, .. } => {
                    for (code, glyph) in naming.codes.iter().flatten() {
                        own[usize::from(*code)] = glyph_name(data, naming, *glyph);
                    }
                }
                _ => {}
            }
        }
        let has_own = own.iter().any(Option::is_some);
        let mut names: Vec<Option<String>> = own;
        if !has_own {
            for (code, name) in names.iter_mut().enumerate() {
                *name = plain.name(code as u8);
            }
        }
        let mut changed = vec![false; 256];
        let differences = changes.map(|d| file.entry(d, "Differences"));
        let mut code = 0usize;
        for item in differences.as_ref().and_then(Object::list).unwrap_or(&[]) {
            match file.get(item) {
                Object::Name(name) => {
                    if let Some(to) = names.get_mut(code) {
                        *to = Some(name.to_string());
                        changed[code] = true;
                    }
                    code += 1;
                }
                other => code = other.int().unwrap_or(0).clamp(0, 256) as usize,
            }
        }
        let first = file.entry(dict, "FirstChar").int().unwrap_or(0).max(0) as usize;
        let widths = numbers(file, dict, "Widths");
        let missing = file.entry(about, "MissingWidth").number();
        let scale = if kind == Some("Type3") {
            let matrix = numbers(file, dict, "FontMatrix");
            let matrix: [f64; 6] = matrix.try_into().unwrap_or([0.001, 0., 0., 0.001, 0., 0.]);
            self.pages = Some(Pages {
                procedures: file
                    .entry(dict, "CharProcs")
                    .dict()
                    .cloned()
                    .unwrap_or_default(),
                matrix,
                resources: file.entry(dict, "Resources"),
                names: names.clone(),
            });
            matrix[0]
        } else {
            0.001
        };
        let list = !widths.is_empty();
        self.widths = (0..256usize)
            .map(|code| {
                let own = code.checked_sub(first).and_then(|n| widths.get(n)).copied();
                let own = own.or(if list { missing.or(Some(0.)) } else { None });
                own.map(|w| (w * scale) as f32)
            })
            .collect();
        let explains = base.is_some() || changes.is_some();
        for code in 0..=255u8 {
            let at = usize::from(code);
            let name = names[at].as_deref();
            let character = match plain {
                Encoding::Symbol | Encoding::Dingbats if !changed[at] => {
                    plain.character(code).map(String::from)
                }
                _ => name.and_then(names::unicode),
            };
            let glyph = match &self.program {
                _ if self.pages.is_some() => Glyph::Page(code),
                Program::Host(_) => character
                    .as_ref()
                    .and_then(|c| c.chars().next())
                    .map_or(Glyph::None, Glyph::Host),
                Program::Type1(font) => name
                    .and_then(|n| font.glyph(n))
                    .map_or(Glyph::None, Glyph::Id),
                Program::Compact { data, naming, .. } => {
                    let of_name = || {
                        let name = name?;
                        (0..naming.glyphs.len() as u16)
                            .find(|g| glyph_name(data, naming, *g).as_deref() == Some(name))
                    };
                    let found = if naming.numbered {
                        Some(u16::from(code))
                    } else {
                        of_name()
                    };
                    found.map_or(Glyph::None, Glyph::Id)
                }
                Program::TrueType(font) => {
                    // A font of symbols is asked by code, whatever names the document gives them.
                    let use_name = explains && !(symbols && has_symbols(font));
                    let id = true_type(font, code, name, character.as_deref(), use_name);
                    if id == 0 { Glyph::None } else { Glyph::Id(id) }
                }
            };
            let text = self.says.as_ref().and_then(|m| m.text(code.into()));
            // Without any word about it, the code is the best guess there is.
            let guess = || {
                character
                    .clone()
                    .or_else(|| Encoding::Win.character(code).map(String::from))
            };
            self.texts.push(text.or_else(guess).unwrap_or_default());
            self.glyphs.push(glyph);
        }
    }

    fn wide(file: &File, dict: &Dict, own: &Dict, program: &Program) -> Wide {
        let entry = file.entry(dict, "Encoding");
        let mut unicode = false;
        let mut ready = |name: &str| {
            let vertical = name.ends_with("-V") || name == "V";
            unicode |= name.contains("UCS2") || name.contains("UTF16");
            Map::identity(vertical)
        };
        let map = match &entry {
            Object::Stream(stream) => {
                let map = Map::read(&file.data_of(stream));
                let base = file.entry(&stream.dict, "UseCMap");
                match base.name().map(str::to_owned).or_else(|| map.base.clone()) {
                    Some(base) => map.onto(ready(&base)),
                    None => match base.stream() {
                        Some(base) => map.onto(Map::read(&file.data_of(base))),
                        None => map,
                    },
                }
            }
            entry => ready(entry.name().unwrap_or("Identity-H")),
        };
        let glyphs = stream_of(file, own, "CIDToGIDMap").map(|s| file.data_of(&s));
        let order = match program {
            Program::Compact { naming, .. } if naming.numbered => {
                let all = naming.glyphs.iter().enumerate();
                all.map(|(glyph, number)| (*number, glyph as u16)).collect()
            }
            _ => HashMap::new(),
        };
        let mut widths = HashMap::new();
        spans(file, own, "W", 1, |number, v| {
            widths.insert(number, (v[0] * 0.001) as f32);
        });
        let mut down = HashMap::new();
        spans(file, own, "W2", 3, |number, v| {
            down.insert(number, [v[0], v[1], v[2]].map(|v| (v * 0.001) as f32));
        });
        let default = numbers(file, own, "DW2");
        let or = |n: usize, or: f64| (default.get(n).copied().unwrap_or(or) * 0.001) as f32;
        Wide {
            map,
            unicode,
            glyphs,
            order,
            widths,
            width: (file.entry(own, "DW").number().unwrap_or(1000.) * 0.001) as f32,
            down,
            down_default: [or(0, 880.), or(1, -1000.)],
        }
    }

    pub fn is_vertical(&self) -> bool {
        self.wide.as_ref().is_some_and(|w| w.map.vertical)
    }

    /// Takes a text apart.
    pub fn chars(&self, text: &[u8], mut each: impl FnMut(Char)) {
        let Some(wide) = &self.wide else {
            for &code in text {
                let at = usize::from(code);
                let glyph = self.glyphs[at].clone();
                let advance = self.widths[at].unwrap_or_else(|| self.host_width(&glyph));
                each(Char {
                    advance: advance.into(),
                    from: [0.; 2],
                    text: self.texts[at].clone(),
                    space: code == 32,
                    glyph,
                });
            }
            return;
        };
        let mut rest = text;
        while !rest.is_empty() {
            let (code, len) = wide.map.next(rest);
            rest = &rest[len.min(rest.len())..];
            let number = wide.map.number(code).unwrap_or(0);
            let small = u16::try_from(number).unwrap_or(0);
            let said = self.says.as_ref().and_then(|m| m.text(code));
            let own = || {
                let c = wide.unicode.then(|| char::from_u32(code)).flatten()?;
                Some(c.to_string())
            };
            let said = said.or_else(own).unwrap_or_default();
            let glyph = match (&self.program, &wide.glyphs) {
                (Program::Host(_), _) => said.chars().next().map_or(Glyph::None, Glyph::Host),
                (Program::TrueType(font), None) if wide.unicode => {
                    let id = said.chars().next().map_or(0, |c| font.glyph_index(c));
                    Glyph::Id(id)
                }
                (_, Some(glyphs)) => {
                    let at = usize::from(small) * 2;
                    let id = glyphs.get(at..at + 2);
                    Glyph::Id(id.map_or(0, |b| u16::from_be_bytes([b[0], b[1]])))
                }
                _ if !wide.order.is_empty() => {
                    Glyph::Id(wide.order.get(&small).copied().unwrap_or(0))
                }
                _ => Glyph::Id(small),
            };
            let width = wide.widths.get(&number).copied().unwrap_or(wide.width);
            let (advance, from) = if wide.map.vertical {
                let [above, down] = wide.down_default;
                let own = wide.down.get(&number).copied();
                let [down, x, y] = own.unwrap_or([down, width * 0.5, above]);
                (down, [x.into(), y.into()])
            } else {
                (width, [0.; 2])
            };
            each(Char {
                advance: advance.into(),
                from,
                text: said,
                space: len == 1 && code == 32,
                glyph,
            });
        }
    }
    fn host_width(&self, glyph: &Glyph) -> f32 {
        match (&self.program, glyph) {
            (Program::Host(face), Glyph::Host(c)) => face.width(*c),
            (Program::Host(face), _) => face.width(' '),
            (Program::Type1(font), Glyph::Id(id)) => font.draw(*id).1 * font.matrix[0],
            (Program::TrueType(font), Glyph::Id(id)) => font.advance_px(*id, 1.),
            _ => 0.5,
        }
    }

    /// What is drawn for a glyph, and how much narrower it gets when a font of the computer is
    /// wider than the one the document means.
    pub fn shape(&self, glyph: &Glyph, advance: f64) -> Option<(Shape, f32)> {
        let known = |m: &Mutex<HashMap<Glyph, Option<Shape>>>| {
            let m = m.lock().unwrap_or_else(PoisonError::into_inner);
            m.get(glyph).cloned()
        };
        let shape = match known(&self.drawn) {
            Some(shape) => shape,
            None => {
                let shape = self.draw(glyph);
                let mut all = self.drawn.lock().unwrap_or_else(PoisonError::into_inner);
                if all.len() >= KEPT {
                    all.clear();
                }
                all.insert(glyph.clone(), shape.clone());
                shape
            }
        }?;
        let mut narrow = 1.;
        if let (Program::Host(face), Glyph::Host(c)) = (&self.program, glyph) {
            let own = face.width(*c);
            if advance > 0. && own > advance as f32 * 1.02 {
                narrow = advance as f32 / own;
            }
        }
        Some((shape, narrow))
    }
    fn draw(&self, glyph: &Glyph) -> Option<Shape> {
        let scaled = |mut steps: Vec<Step>, m: [f32; 6]| {
            let to = |x: &mut f32, y: &mut f32| {
                (*x, *y) = (m[0] * *x + m[2] * *y + m[4], m[1] * *x + m[3] * *y + m[5]);
            };
            for step in &mut steps {
                match step {
                    Step::Move(x, y) | Step::Line(x, y) => to(x, y),
                    Step::Curve([a, b, c, d, x, y]) => {
                        to(a, b);
                        to(c, d);
                        to(x, y);
                    }
                }
            }
            (!steps.is_empty()).then(|| Shape::Outline(Arc::new(steps)))
        };
        match (&self.program, glyph) {
            (Program::Host(face), Glyph::Host(c)) => system::shape(face, *c),
            (Program::TrueType(font), Glyph::Id(id)) => {
                let s = 1. / font.units_per_em();
                scaled(font.outline(*id), [s, 0., 0., s, 0., 0.])
            }
            (Program::Type1(font), Glyph::Id(id)) => scaled(font.draw(*id).0, font.matrix),
            (
                Program::Compact {
                    data,
                    outlines,
                    naming,
                },
                Glyph::Id(id),
            ) => {
                let (mut steps, accent) = outlines.draw_parts(data, *id);
                if let Some([dx, dy, base, top]) = accent {
                    let part = |code: f32| {
                        let name = standard_name(code as u8);
                        let at = naming.glyphs.iter().position(|n| *n == name)?;
                        Some(outlines.draw_parts(data, at as u16).0)
                    };
                    steps.extend(part(base).unwrap_or_default());
                    steps.extend(part(top).unwrap_or_default().iter().map(|s| match *s {
                        Step::Move(x, y) => Step::Move(x + dx, y + dy),
                        Step::Line(x, y) => Step::Line(x + dx, y + dy),
                        Step::Curve([a, b, c, d, x, y]) => {
                            Step::Curve([a + dx, b + dy, c + dx, d + dy, x + dx, y + dy])
                        }
                    }));
                }
                scaled(steps, naming.matrix)
            }
            _ => None,
        }
    }
}

fn glyph_name(data: &[u8], naming: &Naming, glyph: u16) -> Option<String> {
    let number = *naming.glyphs.get(usize::from(glyph))?;
    let own = || naming.own_name(data, number);
    names::standard(number).map(str::to_owned).or_else(own)
}

/// The numbers for ranges of characters: `10 [500 600] 20 30 250`.
fn spans(file: &File, dict: &Dict, key: &str, each: usize, mut give: impl FnMut(u32, &[f64])) {
    let list = file.entry(dict, key);
    let mut items = list.list().unwrap_or_default().iter().map(|o| file.get(o));
    let mut left = 1usize << 18;
    while let (Some(first), Some(second)) = (items.next(), items.next()) {
        let Some(first) = first.int().and_then(|v| u32::try_from(v).ok()) else {
            return;
        };
        if let Some(list) = second.list() {
            let values: Vec<f64> = list
                .iter()
                .map(|v| file.get(v).number().unwrap_or(0.))
                .collect();
            for (n, v) in values.chunks_exact(each).enumerate().take(left) {
                give(first.saturating_add(n as u32), v);
            }
            left = left.saturating_sub(values.len());
        } else {
            let last = second
                .int()
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or(0);
            let values: Vec<f64> = (0..each).filter_map(|_| items.next()?.number()).collect();
            if values.len() < each {
                return;
            }
            for number in (first..=last).take(left) {
                give(number, &values);
            }
            left = left.saturating_sub((last.saturating_sub(first)) as usize);
        }
    }
}

/// A table that says which glyph a code of the font is: its two numbers, and where it begins.
fn tables(font: &TrueTypeFont) -> Vec<(u16, u16, &[u8])> {
    let Some((data, at)) = font.table_at(b"cmap") else {
        return Vec::new();
    };
    let two = |at: usize| Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]));
    let count = usize::from(two(at + 2).unwrap_or(0)).min(64);
    (0..count)
        .filter_map(|n| {
            let r = at + 4 + n * 8;
            let place = usize::from(two(r + 4)?) << 16 | usize::from(two(r + 6)?);
            Some((two(r)?, two(r + 2)?, data.get(at.checked_add(place)?..)?))
        })
        .collect()
}
fn has_symbols(font: &TrueTypeFont) -> bool {
    let tables = tables(font);
    let has = |a: u16, b: u16| tables.iter().any(|t| (t.0, t.1) == (a, b));
    has(3, 0) || !(has(3, 1) || has(3, 10))
}
fn look_up(table: &[u8], code: u32) -> u16 {
    let two = |at: usize| Some(u16::from_be_bytes([*table.get(at)?, *table.get(at + 1)?]));
    let four = |at: usize| Some(u32::from(two(at)?) << 16 | u32::from(two(at + 2)?));
    let small = u16::try_from(code).ok();
    let find = || match two(0)? {
        0 => table.get(6 + code as usize).map(|v| u16::from(*v)),
        4 => {
            let (c, twice) = (small?, usize::from(two(6)?));
            let n = (0..twice / 2).find(|n| two(14 + n * 2).is_some_and(|end| end >= c))?;
            let start = two(16 + twice + n * 2)?;
            (start <= c).then_some(())?;
            let delta = two(16 + twice * 2 + n * 2)?;
            let place = 16 + twice * 3 + n * 2;
            match two(place)? {
                0 => Some(c.wrapping_add(delta)),
                range => {
                    let id = two(place + usize::from(range) + usize::from(c - start) * 2)?;
                    Some(if id == 0 { 0 } else { id.wrapping_add(delta) })
                }
            }
        }
        6 => {
            let n = small?.checked_sub(two(6)?)?;
            (n < two(8)?).then(|| two(10 + usize::from(n) * 2))?
        }
        12 => (0..four(12)?.min(1 << 16) as usize).find_map(|n| {
            let r = 16 + n * 12;
            let (first, last) = (four(r)?, four(r + 4)?);
            (first..=last)
                .contains(&code)
                .then(|| Some((four(r + 8)? + code - first) as u16))?
        }),
        _ => None,
    };
    find().unwrap_or(0)
}

fn true_type(
    font: &TrueTypeFont,
    code: u8,
    name: Option<&str>,
    character: Option<&str>,
    use_name: bool,
) -> u16 {
    let tables = tables(font);
    let table = |a: u16, b: u16| tables.iter().find(|t| (t.0, t.1) == (a, b)).map(|t| t.2);
    let by_name = || {
        let c = character.and_then(|c| c.chars().next());
        if let (Some(c), Some(t)) = (
            c,
            table(3, 1).or_else(|| table(0, 3)).or_else(|| table(3, 10)),
        ) {
            // A few characters go by two numbers.
            let other = match c {
                'Ω' => '\u{2126}',
                'Δ' => '\u{2206}',
                'µ' => 'μ',
                '\u{ad}' => '-',
                '\u{a0}' => ' ',
                '⁄' => '\u{2215}',
                '⋅' => '·',
                'ˉ' => '¯',
                c => c,
            };
            for c in [c, other] {
                let id = look_up(t, c.into());
                if id != 0 {
                    return id;
                }
            }
        }
        if let (Some(name), Some(t)) = (name, table(1, 0)) {
            let mac = (0..=255u8).find(|c| Encoding::Mac.name(*c).as_deref() == Some(name));
            if let Some(mac) = mac {
                let id = look_up(t, mac.into());
                if id != 0 {
                    return id;
                }
            }
        }
        name.and_then(|n| own_name(font, n)).unwrap_or(0)
    };
    let by_code = || {
        let code = u32::from(code);
        if let Some(t) = table(3, 0) {
            for high in [0, 0xf000, 0xf100, 0xf200] {
                let id = look_up(t, high | code);
                if id != 0 {
                    return id;
                }
            }
        }
        if let Some(t) = table(1, 0) {
            let id = look_up(t, code);
            if id != 0 {
                return id;
            }
        }
        if tables.is_empty() {
            return code as u16;
        }
        tables
            .iter()
            .map(|t| look_up(t.2, code))
            .find(|id| *id != 0)
            .unwrap_or(0)
    };
    let id = if use_name { by_name() } else { by_code() };
    match id {
        0 if use_name => by_code(),
        0 => by_name(),
        id => id,
    }
}

/// The glyph with this name in the font's own list, or one whose name is a number.
fn own_name(font: &TrueTypeFont, name: &str) -> Option<u16> {
    let list = || {
        let (data, at) = font.table_at(b"post")?;
        let two = |at: usize| Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]));
        ((two(at)?, two(at + 2)?) == (2, 0)).then_some(())?;
        let count = usize::from(two(at + 32)?);
        let mut own = Vec::new();
        let mut p = at + 34 + count * 2;
        while let Some(&len) = data.get(p) {
            let Some(text) = data.get(p + 1..p + 1 + usize::from(len)) else {
                break;
            };
            own.push(text);
            p += 1 + usize::from(len);
            if own.len() > count {
                break;
            }
        }
        (0..count).find(|n| {
            two(at + 34 + n * 2)
                .and_then(|i| own.get(usize::from(i).checked_sub(258)?))
                .is_some_and(|own| *own == name.as_bytes())
        })
    };
    if let Some(glyph) = list() {
        return Some(glyph as u16);
    }
    let digits = name.trim_start_matches(|c: char| !c.is_ascii_digit());
    let known = ["g", "glyph", "gid", "index", "cid"];
    let front = &name[..name.len() - digits.len()];
    let id = known.contains(&front).then(|| digits.parse().ok())??;
    (id < font.glyphs()).then_some(id)
}
