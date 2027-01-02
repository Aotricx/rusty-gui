//! Goes through what a page says and paints it, or collects its text.
use super::color::{Rgb, Space};
use super::file::File;
use super::font::{Font, Shape};
use super::function::Function;
use super::function::numbers;
use super::image::{Kept, Picture, Sampler};
use super::object::{Bytes, Dict, Lexer, Object, Stream, Token, is_space};
use super::paint::{
    Area, Blend, CLOSE, Clip, Layer, Matrix, Paint, Pen, Soft, Source, Surface, bounds, filled,
    stroked,
};
use super::shade::Shade;
use crate::Point;
use crate::cff::Step;
use crate::graphics::{FillRule, LineCap, LineJoin};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};

/// Drawings inside drawings, and states put aside.
const MAX_FRAMES: usize = 40;
const MAX_NESTED: usize = 6;
const MAX_SAVED: usize = 4096;
/// Parts of one path, and everything one page may do. A page that does more was made to hang.
const MAX_PATH: usize = 1 << 21;
const MAX_WORK: usize = 40_000_000;
/// Pixels that count as one of these: what is worked out for each pixel, and a plain color. A page
/// gets hundreds of gradients over all of it, and a few seconds to a minute are the end.
const MIXED: usize = 16;
const PLAIN: usize = 64;
/// Letters that are drawings may hold such letters, but not without end.
const MAX_LETTERS: usize = 2;
/// Pixels of one side of a repeated pattern.
const MAX_CELL: f64 = 3000.;

/// What all pages of a document share.
pub(super) struct Shared {
    pub file: File,
    pub fonts: Mutex<HashMap<u32, Arc<Font>>>,
    pub pictures: Mutex<Kept>,
    /// Groups of content that the document has turned off.
    pub hidden: HashSet<u32>,
}

/// One character on a page.
#[derive(Clone, Debug)]
pub(super) struct Letter {
    pub text: String,
    /// Left, top, right, bottom.
    pub place: [f64; 4],
    /// Which way the line goes, as a vector of the length 1.
    pub along: (f64, f64),
}

#[derive(Clone)]
struct Ink {
    space: Space,
    values: Vec<f64>,
    rgb: Rgb,
    pattern: Option<Object>,
}
impl Ink {
    fn new(space: Space) -> Self {
        let values = space.first();
        Self {
            rgb: space.rgb(&values),
            values,
            space,
            pattern: None,
        }
    }
}

#[derive(Clone)]
struct State {
    map: Matrix,
    clip: Clip,
    fill: Ink,
    stroke: Ink,
    pen: Pen,
    fill_alpha: f64,
    stroke_alpha: f64,
    blend: Blend,
    soft: Option<Arc<Soft>>,
    font: Option<Arc<Font>>,
    size: f64,
    between: f64,
    words: f64,
    wide: f64,
    leading: f64,
    rise: f64,
    mode: i64,
}
impl State {
    fn new(map: Matrix, area: Area) -> Self {
        Self {
            map,
            clip: Clip::new(area),
            fill: Ink::new(Space::Gray),
            stroke: Ink::new(Space::Gray),
            pen: Pen {
                width: 1.,
                cap: LineCap::Butt,
                join: LineJoin::Miter,
                miter: 10.,
                dash: Vec::new(),
                phase: 0.,
            },
            fill_alpha: 1.,
            stroke_alpha: 1.,
            blend: Blend::Normal,
            soft: None,
            font: None,
            size: 0.,
            between: 0.,
            words: 0.,
            wide: 1.,
            leading: 0.,
            rise: 0.,
            mode: 0,
        }
    }
}

/// Something with operators: the page, or a drawing inside it.
struct Frame {
    data: Arc<[u8]>,
    at: usize,
    resources: Arc<Dict>,
    /// Where patterns begin.
    base: Matrix,
    /// States that were put aside before it, and the one to go on with after it.
    saved: usize,
    after: Option<Box<State>>,
    /// Whether it was painted on a layer of its own.
    layer: bool,
    /// Whether what it paints takes the color from outside.
    colorless: bool,
    marked: usize,
}

struct Cell {
    layer: Layer,
    back: Matrix,
    from: (f64, f64),
    step: (f64, f64),
    size: (f64, f64),
}
impl Cell {
    fn at(&self, x: i32, y: i32) -> [u8; 4] {
        let (x, y) = self.back.apply(f64::from(x) + 0.5, f64::from(y) + 0.5);
        let one = |v: f64, from: f64, step: f64, size: f64| {
            ((v - from).rem_euclid(step) / step * size) as i32
        };
        self.layer.at(
            one(x, self.from.0, self.step.0, self.size.0),
            one(y, self.from.1, self.step.1, self.size.1),
        )
    }
}

pub(super) struct Job {
    shared: Arc<Shared>,
    surface: Option<Surface>,
    letters: Option<Vec<Letter>>,
    frames: Vec<Frame>,
    state: State,
    saved: Vec<State>,
    values: Vec<Object>,
    path: Vec<Step>,
    from: (f32, f32),
    at: (f32, f32),
    clip_next: Option<FillRule>,
    text: Matrix,
    line: Matrix,
    text_clip: Option<Vec<Vec<Point>>>,
    /// For each part that is marked: whether it is hidden, and what it says instead.
    marked: Vec<(bool, Option<String>)>,
    cells: HashMap<(u32, Rgb), Option<Arc<Cell>>>,
    depth: usize,
    operators: usize,
    work: usize,
    /// Letters that are drawings and are being drawn inside each other.
    drawn: usize,
    area: Area,
}

fn rule(even: bool) -> FillRule {
    if even {
        FillRule::EvenOdd
    } else {
        FillRule::NonZero
    }
}
/// A text a document says something with, in either of its two alphabets.
pub(super) fn words(text: &[u8]) -> String {
    let pairs = |t: &[u8], f: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = t.chunks_exact(2).map(|c| f([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match text {
        [0xfe, 0xff, rest @ ..] => pairs(rest, u16::from_be_bytes),
        [0xff, 0xfe, rest @ ..] => pairs(rest, u16::from_le_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => text
            .iter()
            .map(|b| {
                super::names::Encoding::Win
                    .character(*b)
                    .unwrap_or(char::from(*b))
            })
            .collect(),
    }
}

impl Job {
    pub fn new(shared: Arc<Shared>, map: Matrix, area: Area, surface: Option<Surface>) -> Self {
        Self {
            shared,
            letters: surface.is_none().then(Vec::new),
            surface,
            frames: Vec::new(),
            state: State::new(map, area),
            saved: Vec::new(),
            values: Vec::new(),
            path: Vec::new(),
            from: (0., 0.),
            at: (0., 0.),
            clip_next: None,
            text: Matrix::SAME,
            line: Matrix::SAME,
            text_clip: None,
            marked: Vec::new(),
            cells: HashMap::new(),
            depth: 0,
            operators: 0,
            work: 0,
            drawn: 0,
            area,
        }
    }
    pub fn finish(self) -> (Option<Layer>, Vec<Letter>) {
        let layer = self.surface.and_then(|mut s| s.layers.drain(..).next());
        (layer, self.letters.unwrap_or_default())
    }
    /// Adds something to go through, before what is there already.
    pub fn push(&mut self, data: Arc<[u8]>, resources: Arc<Dict>) {
        self.spend(data.len(), PLAIN);
        self.frames.push(Frame {
            data,
            at: 0,
            resources,
            base: self.state.map,
            saved: self.saved.len(),
            after: Some(Box::new(self.state.clone())),
            layer: false,
            colorless: false,
            marked: self.marked.len(),
        });
    }
    /// Goes on with something that lies on the page. `fit` moves it to its place.
    pub fn over(&mut self, form: &Arc<Stream>, fit: Matrix, outer: &Arc<Dict>) {
        let map = self.state.map;
        self.state.map = fit.then(map);
        self.form(form, outer, false);
        match self.frames.last_mut().and_then(|f| f.after.as_mut()) {
            Some(after) => after.map = map,
            None => self.state.map = map,
        }
    }
    /// Counts work that one operator causes, `each` parts as much as an operator.
    fn spend(&mut self, parts: usize, each: usize) {
        self.work = self.work.saturating_add(parts / each);
    }
    fn is_hidden(&self) -> bool {
        self.marked.iter().any(|m| m.0)
    }

    /// Does the next thing. `false` when nothing is left.
    pub fn step(&mut self) -> bool {
        let Some(frame) = self.frames.last_mut() else {
            return false;
        };
        self.work = self.work.saturating_add(1);
        if self.work > MAX_WORK || self.shared.file.budget.exhausted() {
            self.shared.file.budget.fail();
            self.frames.clear();
            return false;
        }
        let data = Arc::clone(&frame.data);
        let mut lexer = Lexer::new(&data, frame.at);
        loop {
            match lexer.next(false) {
                Some(Token::Value(v)) => {
                    if self.values.len() < 1024 {
                        self.values.push(v);
                    }
                }
                Some(Token::Word(word)) => {
                    if self.operators >= self.shared.file.budget.limits.operators {
                        self.shared.file.budget.fail();
                        return false;
                    }
                    self.operators += 1;
                    if word == b"BI" {
                        self.inline(&mut lexer);
                    } else {
                        // What an operator lacks makes it do nothing.
                        let _ = self.operator(word);
                    }
                    self.values.clear();
                    // The frames above this one may be new, so it is found by its data.
                    if let Some(frame) = self
                        .frames
                        .iter_mut()
                        .rev()
                        .find(|f| Arc::ptr_eq(&f.data, &data))
                    {
                        frame.at = lexer.at;
                    }
                    return true;
                }
                None => {
                    self.values.clear();
                    self.end();
                    return true;
                }
            }
        }
    }
    /// Goes on until there are only `count` frames.
    fn run(&mut self, count: usize) {
        while self.frames.len() > count && self.step() {}
    }
    fn end(&mut self) {
        let Some(frame) = self.frames.pop() else {
            return;
        };
        self.saved.truncate(frame.saved);
        self.marked.truncate(frame.marked);
        self.path.clear();
        self.clip_next = None;
        if let Some(state) = frame.after {
            self.state = *state;
        }
        if frame.layer {
            if let Some(surface) = &mut self.surface {
                if let Some(layer) = surface.end() {
                    let s = &self.state;
                    surface.merge(&layer, &s.clip, s.fill_alpha, s.blend, s.soft.as_deref());
                }
            }
        }
    }

    fn resource(&self, kind: &str, name: &str) -> Object {
        let file = &self.shared.file;
        for frame in self.frames.iter().rev() {
            let list = file.entry(&frame.resources, kind);
            if let Some(v) = list.dict().map(|d| d.raw(name)).filter(|v| !v.is_null()) {
                return v.clone();
            }
        }
        Object::Null
    }
    fn resources(&self) -> Option<Arc<Dict>> {
        self.frames.last().map(|f| Arc::clone(&f.resources))
    }
    fn number(&self, n: usize) -> Option<f64> {
        self.values.get(n)?.number()
    }
    /// The last `N` values as numbers.
    fn last<const N: usize>(&self) -> Option<[f64; N]> {
        let from = self.values.len().checked_sub(N)?;
        let mut out = [0.; N];
        for (to, v) in out.iter_mut().zip(&self.values[from..]) {
            *to = v.number()?;
        }
        Some(out)
    }
    fn name(&self) -> Option<Arc<str>> {
        match self.values.last()? {
            Object::Name(name) => Some(Arc::clone(name)),
            _ => None,
        }
    }

    fn operator(&mut self, word: &[u8]) -> Option<()> {
        match word {
            b"q" => {
                if self.saved.len() < MAX_SAVED {
                    self.saved.push(self.state.clone());
                }
            }
            b"Q" => {
                if self.saved.len() > self.frames.last()?.saved {
                    self.state = self.saved.pop()?;
                }
            }
            b"cm" => self.state.map = Matrix(self.last()?).then(self.state.map),
            b"w" => self.state.pen.width = self.number(0)?,
            b"J" => {
                self.state.pen.cap = match self.values.first()?.int()? {
                    1 => LineCap::Round,
                    2 => LineCap::Square,
                    _ => LineCap::Butt,
                }
            }
            b"j" => {
                self.state.pen.join = match self.values.first()?.int()? {
                    1 => LineJoin::Round,
                    2 => LineJoin::Bevel,
                    _ => LineJoin::Miter,
                }
            }
            b"M" => self.state.pen.miter = self.number(0)?,
            b"d" => {
                let list = self.values.first()?.list()?;
                self.state.pen.dash = list.iter().filter_map(Object::number).collect();
                self.state.pen.phase = self.number(1).unwrap_or(0.);
            }
            b"gs" => self.settings()?,

            b"m" => {
                let [x, y] = self.last()?.map(|v: f64| v as f32);
                self.add(Step::Move(x, y));
                (self.from, self.at) = ((x, y), (x, y));
            }
            b"l" => {
                let [x, y] = self.last()?.map(|v: f64| v as f32);
                self.add(Step::Line(x, y));
                self.at = (x, y);
            }
            b"c" => {
                let c: [f32; 6] = self.last()?.map(|v: f64| v as f32);
                self.curve(c);
            }
            b"v" => {
                let [a, b, x, y] = self.last()?.map(|v: f64| v as f32);
                self.curve([self.at.0, self.at.1, a, b, x, y]);
            }
            b"y" => {
                let [a, b, x, y] = self.last()?.map(|v: f64| v as f32);
                self.curve([a, b, x, y, x, y]);
            }
            b"h" => self.close(),
            b"re" => {
                let [x, y, w, h] = self.last()?.map(|v: f64| v as f32);
                self.add(Step::Move(x, y));
                for (x, y) in [(x + w, y), (x + w, y + h), (x, y + h)] {
                    self.add(Step::Line(x, y));
                }
                self.add(CLOSE);
                (self.from, self.at) = ((x, y), (x, y));
            }
            b"S" => self.paint(None, true),
            b"s" => {
                self.close();
                self.paint(None, true);
            }
            b"f" | b"F" => self.paint(Some(false), false),
            b"f*" => self.paint(Some(true), false),
            b"B" => self.paint(Some(false), true),
            b"B*" => self.paint(Some(true), true),
            b"b" => {
                self.close();
                self.paint(Some(false), true);
            }
            b"b*" => {
                self.close();
                self.paint(Some(true), true);
            }
            b"n" => self.paint(None, false),
            b"W" => self.clip_next = Some(FillRule::NonZero),
            b"W*" => self.clip_next = Some(FillRule::EvenOdd),

            b"CS" | b"cs" => {
                let resources = self.resources()?;
                let name = Object::Name(self.name()?);
                let space = Space::read(&self.shared.file, &name, Some(&resources))?;
                self.ink(word == b"CS", Ink::new(space));
            }
            b"SC" | b"SCN" | b"sc" | b"scn" => {
                let stroke = word[0] == b'S';
                let mut ink = if stroke {
                    self.state.stroke.clone()
                } else {
                    self.state.fill.clone()
                };
                ink.values = self.values.iter().filter_map(Object::number).collect();
                if let Space::Pattern(base) = &ink.space {
                    if let Some(base) = base {
                        ink.rgb = base.rgb(&ink.values);
                    }
                    let name = self.name()?;
                    ink.pattern = Some(self.resource("Pattern", &name));
                } else {
                    ink.rgb = ink.space.rgb(&ink.values);
                }
                self.ink(stroke, ink);
            }
            b"G" | b"g" | b"RG" | b"rg" | b"K" | b"k" => {
                let stroke = word[0].is_ascii_uppercase();
                let space = match word.len() {
                    2 => Space::Rgb,
                    _ if word == b"K" || word == b"k" => Space::Cmyk,
                    _ => Space::Gray,
                };
                let mut ink = Ink::new(space);
                ink.values = self.values.iter().filter_map(Object::number).collect();
                ink.rgb = ink.space.rgb(&ink.values);
                self.ink(stroke, ink);
            }

            b"sh" => {
                let name = self.name()?;
                if self.is_hidden() || self.surface.is_none() {
                    return None;
                }
                let area = self.state.clip.area;
                self.spend(area.width() * area.height(), MIXED);
                let shading = self.resource("Shading", &name);
                let resources = self.resources()?;
                let map = self.state.map;
                let file = &self.shared.file;
                let shade = Shade::read(file, &shading, Some(&resources), map, area, false)?;
                let read = |x: i32, y: i32| shade.at(x, y);
                let s = &self.state;
                let paint = Paint {
                    source: Source::Each(&read),
                    alpha: s.fill_alpha,
                    blend: s.blend,
                    soft: s.soft.as_deref(),
                };
                self.surface.as_mut()?.cover(area, &s.clip, &paint);
            }
            b"Do" => {
                let name = self.name()?;
                let object = self.resource("XObject", &name);
                self.object(&object)?;
            }

            b"BT" => {
                (self.text, self.line) = (Matrix::SAME, Matrix::SAME);
                self.text_clip = None;
            }
            b"ET" => {
                if let Some(contours) = self.text_clip.take() {
                    let clip = self.state.clip.within(&contours, FillRule::NonZero);
                    self.state.clip = clip;
                }
            }
            b"Tc" => self.state.between = self.number(0)?,
            b"Tw" => self.state.words = self.number(0)?,
            b"Tz" => self.state.wide = self.number(0)? / 100.,
            b"TL" => self.state.leading = self.number(0)?,
            b"Ts" => self.state.rise = self.number(0)?,
            b"Tr" => self.state.mode = self.values.first()?.int()?,
            b"Tf" => {
                self.state.size = self.number(1)?;
                let Object::Name(name) = self.values.first()?.clone() else {
                    return None;
                };
                let font = self.resource("Font", &name);
                self.state.font = self.font(&font);
            }
            b"Td" => {
                let [x, y] = self.last()?;
                self.next_line(x, y);
            }
            b"TD" => {
                let [x, y] = self.last()?;
                self.state.leading = -y;
                self.next_line(x, y);
            }
            b"Tm" => {
                self.text = Matrix(self.last()?);
                self.line = self.text;
            }
            b"T*" => self.next_line(0., -self.state.leading),
            b"Tj" => self.show(&self.values.last()?.clone()),
            b"TJ" => {
                let list = self.values.last()?.clone();
                for item in list.list()? {
                    self.show(item);
                }
            }
            b"'" => {
                self.next_line(0., -self.state.leading);
                self.show(&self.values.last()?.clone());
            }
            b"\"" => {
                self.state.words = self.number(0)?;
                self.state.between = self.number(1)?;
                self.next_line(0., -self.state.leading);
                self.show(&self.values.last()?.clone());
            }
            b"d1" => self.frames.last_mut()?.colorless = true,

            b"BMC" => self.mark(false, None),
            b"BDC" => {
                let kind = self.values.first()?.name()?.to_owned();
                let about = match self.values.get(1)? {
                    Object::Name(name) => self.resource("Properties", name),
                    other => other.clone(),
                };
                let hidden = kind == "OC" && self.turned_off(&about);
                let file = &self.shared.file;
                let about = file.get(&about);
                let says = about.dict().map(|d| file.entry(d, "ActualText"));
                let says = says.as_ref().and_then(Object::text).map(words);
                self.mark(hidden, says);
            }
            b"EMC" => {
                let kept = self.frames.last()?.marked;
                self.marked
                    .truncate(self.marked.len().saturating_sub(1).max(kept));
            }
            _ => {}
        }
        Some(())
    }
    fn mark(&mut self, hidden: bool, says: Option<String>) {
        if self.marked.len() < MAX_SAVED {
            self.marked.push((hidden, says));
        }
    }
    /// Whether the document shows this group of content.
    fn turned_off(&self, group: &Object) -> bool {
        let file = &self.shared.file;
        let off = |o: &Object| match o {
            Object::Ref((number, _)) => self.shared.hidden.contains(number),
            _ => false,
        };
        if off(group) {
            return true;
        }
        let own = file.get(group);
        let Some(dict) = own.dict() else { return false };
        if dict.raw("Type").name() != Some("OCMD") {
            return false;
        }
        let groups = match dict.raw("OCGs") {
            Object::Ref(id) => match file.get(&Object::Ref(*id)) {
                Object::List(list) => list.to_vec(),
                _ => vec![Object::Ref(*id)],
            },
            Object::List(list) => list.to_vec(),
            _ => return false,
        };
        if groups.is_empty() {
            return false;
        }
        match file.entry(dict, "P").name() {
            Some("AllOn") => groups.iter().any(off),
            Some("AnyOff") => !groups.iter().any(off),
            Some("AllOff") => !groups.iter().all(off),
            _ => groups.iter().all(off),
        }
    }

    fn ink(&mut self, stroke: bool, ink: Ink) {
        if self.frames.last().is_some_and(|f| f.colorless) {
            return;
        }
        if stroke {
            self.state.stroke = ink;
        } else {
            self.state.fill = ink;
        }
    }
    fn add(&mut self, step: Step) {
        if self.path.len() < MAX_PATH {
            self.path.push(step);
        }
    }
    fn curve(&mut self, c: [f32; 6]) {
        self.add(Step::Curve(c));
        self.at = (c[4], c[5]);
    }
    fn close(&mut self) {
        self.add(CLOSE);
        self.at = self.from;
    }

    fn settings(&mut self) -> Option<()> {
        let name = self.name()?;
        let shared = Arc::clone(&self.shared);
        let file = &shared.file;
        let object = file.get(&self.resource("ExtGState", &name));
        let dict = object.dict()?;
        let number = |key: &str| file.entry(dict, key).number();
        let s = &mut self.state;
        s.pen.width = number("LW").unwrap_or(s.pen.width);
        s.pen.miter = number("ML").unwrap_or(s.pen.miter);
        s.fill_alpha = number("ca").unwrap_or(s.fill_alpha);
        s.stroke_alpha = number("CA").unwrap_or(s.stroke_alpha);
        if let Some(cap) = number("LC") {
            s.pen.cap = match cap as i64 {
                1 => LineCap::Round,
                2 => LineCap::Square,
                _ => LineCap::Butt,
            };
        }
        if let Some(join) = number("LJ") {
            s.pen.join = match join as i64 {
                1 => LineJoin::Round,
                2 => LineJoin::Bevel,
                _ => LineJoin::Miter,
            };
        }
        if let [pattern, phase] = file.entry(dict, "D").list().unwrap_or_default() {
            let pattern = file.get(pattern);
            let list = pattern.list().unwrap_or_default().iter();
            s.pen.dash = list.filter_map(|v| file.get(v).number()).collect();
            s.pen.phase = file.get(phase).number().unwrap_or(0.);
        }
        let blend = file.entry(dict, "BM");
        let names = match &blend {
            Object::List(list) => list.iter().map(|v| file.get(v)).collect(),
            other => vec![other.clone()],
        };
        if let Some(blend) = names.iter().filter_map(Object::name).find_map(Blend::of) {
            s.blend = blend;
        }
        if let [font, size] = file.entry(dict, "Font").list().unwrap_or_default() {
            s.size = file.get(size).number()?;
            self.state.font = self.font(font);
        }
        match file.entry(dict, "SMask") {
            Object::Name(_) => self.state.soft = None,
            Object::Dict(mask) if self.surface.is_some() => {
                self.state.soft = self.soft(&mask).map(Arc::new);
            }
            _ => {}
        }
        Some(())
    }
    /// A job for something that is painted on its own and used by this one.
    fn nested(&self, map: Matrix, area: Area, paper: [u8; 4]) -> Option<Self> {
        if self.depth >= MAX_NESTED {
            self.shared.file.budget.fail();
            return None;
        }
        if area.is_empty()
            || !self
                .shared
                .file
                .budget
                .spend(area.width().saturating_mul(area.height()).saturating_mul(4))
        {
            return None;
        }
        let surface = Surface::new(area, paper);
        let mut job = Self::new(Arc::clone(&self.shared), map, area, Some(surface));
        job.depth = self.depth + 1;
        job.work = self.work;
        job.operators = self.operators;
        job.drawn = self.drawn;
        job.spend(area.width() * area.height(), MIXED);
        Some(job)
    }
    fn soft(&mut self, mask: &Dict) -> Option<Soft> {
        let shared = Arc::clone(&self.shared);
        let file = &shared.file;
        let form = file.entry(mask, "G");
        let form = form.stream()?;
        let light = file.entry(mask, "S").name() == Some("Luminosity");
        let group = file.entry(&form.dict, "Group");
        let space = group
            .dict()
            .map(|g| g.raw("CS").clone())
            .unwrap_or_default();
        let space = Space::read(file, &space, None).unwrap_or(Space::Gray);
        let back = numbers(file, mask, "BC");
        let back = if back.is_empty() { space.first() } else { back };
        let curve = Function::read(file, mask.raw("TR"));
        let mut job = self.nested(self.state.map, self.area, [0; 4])?;
        let resources = self.resources()?;
        job.form(form, &resources, true);
        job.run(0);
        self.work = job.work;
        self.operators = job.operators;
        let (layer, _) = job.finish();
        let table: Vec<u8> = (0..=255u8)
            .map(|v| match &curve {
                Some(f) => {
                    let out = f.run(&[f64::from(v) / 255.]);
                    let out = out.first().copied().unwrap_or(0.);
                    (out.clamp(0., 1.) * 255. + 0.5) as u8
                }
                None => v,
            })
            .collect();
        let on = light.then(|| space.rgb(&back));
        Some(layer?.soft(on, |v| table[usize::from(v)]))
    }

    fn font(&self, object: &Object) -> Option<Arc<Font>> {
        let file = &self.shared.file;
        let known = || {
            self.shared
                .fonts
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        let number = match object {
            Object::Ref((number, _)) => Some(*number),
            _ => None,
        };
        if let Some(font) = number.and_then(|n| known().get(&n).cloned()) {
            return Some(font);
        }
        let own = file.get(object);
        let font = Arc::new(Font::read(file, own.dict()?));
        if let Some(number) = number {
            known().insert(number, Arc::clone(&font));
        }
        Some(font)
    }

    /// Paints the path and forgets it. `fill` says by which rule, when it is filled.
    fn paint(&mut self, fill: Option<bool>, stroke: bool) {
        let path = std::mem::take(&mut self.path);
        let map = self.state.map;
        if self.surface.is_some() && !self.is_hidden() {
            if let Some(even) = fill {
                let contours = filled(&path, map);
                self.contours(&contours, rule(even), false);
            }
            if stroke {
                let contours = stroked(&path, map, &self.state.pen);
                self.contours(&contours, FillRule::NonZero, true);
            }
        }
        if let Some(rule) = self.clip_next.take() {
            self.state.clip = self.state.clip.within(&filled(&path, map), rule);
        }
        self.path = path;
        self.path.clear();
    }
    fn contours(&mut self, contours: &[Vec<Point>], rule: FillRule, stroke: bool) {
        let ink = if stroke {
            &self.state.stroke
        } else {
            &self.state.fill
        };
        if matches!(ink.space, Space::Inks { none: true, .. }) {
            return;
        }
        let rgb = ink.rgb;
        let pattern = ink.pattern.clone();
        let area = bounds(contours).cut(self.state.clip.area);
        let each = if pattern.is_some() { MIXED } else { PLAIN };
        self.spend(area.width() * area.height(), each);
        let alpha = if stroke {
            self.state.stroke_alpha
        } else {
            self.state.fill_alpha
        };
        let mut cell = None;
        let mut shade = None;
        if let Some(pattern) = pattern {
            let shared = Arc::clone(&self.shared);
            let own = shared.file.get(&pattern);
            let Some(dict) = own.dict() else { return };
            let base = self.frames.last().map_or(Matrix::SAME, |f| f.base);
            let map = Matrix::of(&numbers(&shared.file, dict, "Matrix")).then(base);
            if dict.raw("PatternType").int() == Some(2) {
                let resources = self.resources();
                let area = self.state.clip.area;
                let object = dict.raw("Shading");
                let resources = resources.as_deref();
                shade = Shade::read(&shared.file, object, resources, map, area, true);
            } else if let Some(stream) = own.stream() {
                cell = self.cell(stream, map, rgb);
            }
            if cell.is_none() && shade.is_none() {
                return;
            }
        }
        let Some(surface) = &mut self.surface else {
            return;
        };
        let s = &self.state;
        let from_cell;
        let from_shade;
        let source = if let Some(cell) = &cell {
            from_cell = |x: i32, y: i32| cell.at(x, y);
            Source::Each(&from_cell)
        } else if let Some(shade) = &shade {
            from_shade = |x: i32, y: i32| shade.at(x, y);
            Source::Each(&from_shade)
        } else {
            Source::Plain(rgb)
        };
        let paint = Paint {
            source,
            alpha,
            blend: s.blend,
            soft: s.soft.as_deref(),
        };
        surface.fill(contours, rule, &s.clip, &paint);
    }
    /// One piece of a pattern that repeats.
    fn cell(&mut self, stream: &Arc<Stream>, map: Matrix, rgb: Rgb) -> Option<Arc<Cell>> {
        let key = (stream.id.0, rgb);
        if let Some(known) = self.cells.get(&key) {
            return known.clone();
        }
        let shared = Arc::clone(&self.shared);
        let file = &shared.file;
        let dict = &stream.dict;
        let mut make = || -> Option<Arc<Cell>> {
            let [x0, y0, x1, y1]: [f64; 4] = numbers(file, dict, "BBox").try_into().ok()?;
            let (x0, y0, x1, y1) = (x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
            let step = |key: &str, or: f64| {
                let v = file.entry(dict, key).number().unwrap_or(or).abs();
                if v > 0. { v } else { or }
            };
            let (sx, sy) = (step("XStep", x1 - x0), step("YStep", y1 - y0));
            let [a, b, c, d, ..] = map.0;
            let side = |step: f64, much: f64| (step * much).round().clamp(1., MAX_CELL);
            let (w, h) = (side(sx, a.hypot(b)), side(sy, c.hypot(d)));
            let own = Matrix([w / sx, 0., 0., h / sy, -x0 * w / sx, -y0 * h / sy]);
            let area = Area::around(own.bounds([x0, y0, x1, y1]));
            if area.width() * area.height() > (MAX_CELL * MAX_CELL) as usize * 2 {
                return None;
            }
            let mut job = self.nested(own, area, [0; 4])?;
            if file.entry(dict, "PaintType").int() == Some(2) {
                job.state.fill.rgb = rgb;
                job.state.stroke.rgb = rgb;
            }
            let resources = file.entry(dict, "Resources");
            let resources = resources.dict().cloned().map(Arc::new);
            job.push(file.data_of(stream).into(), resources.or(self.resources())?);
            job.frames.last_mut()?.colorless = file.entry(dict, "PaintType").int() == Some(2);
            job.run(0);
            self.work = job.work;
            self.operators = job.operators;
            let (layer, _) = job.finish();
            let layer = layer?;
            // Pieces that are larger than their distance lie over each other.
            let whole = Area {
                x0: 0,
                y0: 0,
                x1: w as i32,
                y1: h as i32,
            };
            if !file.budget.spend(whole.width() * whole.height() * 4) {
                return None;
            }
            let mut surface = Surface::new(whole, [0; 4]);
            let clip = Clip::new(whole);
            let reach = |from: i32, to: i32, size: f64| {
                let size = size as i32;
                (-(to.max(1) - 1) / size).max(-4)..=(-from).div_euclid(size).clamp(0, 4)
            };
            for ny in reach(area.y0, area.y1, h) {
                for nx in reach(area.x0, area.x1, w) {
                    let (dx, dy) = (nx * w as i32, ny * h as i32);
                    let read = |x: i32, y: i32| layer.at(x - dx, y - dy);
                    let paint = Paint {
                        source: Source::Each(&read),
                        alpha: 1.,
                        blend: Blend::Normal,
                        soft: None,
                    };
                    surface.cover(whole, &clip, &paint);
                }
            }
            Some(Arc::new(Cell {
                layer: surface.layers.pop()?,
                back: map.back()?,
                from: (x0, y0),
                step: (sx, sy),
                size: (w, h),
            }))
        };
        let cell = make();
        self.cells.insert(key, cell.clone());
        cell
    }

    /// A picture or a drawing that has a name.
    fn object(&mut self, object: &Object) -> Option<()> {
        let shared = Arc::clone(&self.shared);
        let file = &shared.file;
        let own = file.get(object);
        let stream = own.stream()?;
        if self.is_hidden() || self.turned_off(stream.dict.raw("OC")) {
            return None;
        }
        match file.entry(&stream.dict, "Subtype").name()? {
            "Form" => {
                let resources = self.resources()?;
                self.form(stream, &resources, false);
            }
            "Image" if self.surface.is_some() => {
                let known = || {
                    shared
                        .pictures
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                };
                let number = stream.id.0;
                let kept = known().get(number);
                let picture = match kept {
                    Some(picture) => picture,
                    None => {
                        let resources = self.resources();
                        let picture = Picture::read(file, stream, resources.as_deref());
                        let picture = picture.map(Arc::new);
                        known().put(number, picture.clone());
                        picture
                    }
                };
                self.picture(&*picture?);
            }
            _ => {}
        }
        Some(())
    }
    /// Goes on with a drawing. `alone` when it has its own surface already.
    pub fn form(&mut self, stream: &Arc<Stream>, outer: &Arc<Dict>, alone: bool) {
        if self.frames.len() >= MAX_FRAMES {
            self.shared.file.budget.fail();
            return;
        }
        let shared = Arc::clone(&self.shared);
        let file = &shared.file;
        let dict = &stream.dict;
        let resources = file.entry(dict, "Resources");
        let resources = resources.dict().cloned().map(Arc::new);
        let data = file.data_of(stream);
        self.push(data.into(), resources.unwrap_or_else(|| Arc::clone(outer)));
        self.state.map = Matrix::of(&numbers(file, dict, "Matrix")).then(self.state.map);
        let base = self.state.map;
        if let Ok([x0, y0, x1, y1]) = <[f64; 4]>::try_from(numbers(file, dict, "BBox")) {
            let [x0, y0, x1, y1] = [x0, y0, x1, y1].map(|v| v as f32);
            let steps = [
                Step::Move(x0, y0),
                Step::Line(x1, y0),
                Step::Line(x1, y1),
                Step::Line(x0, y1),
            ];
            let contours = filled(&steps, base);
            self.state.clip = self.state.clip.within(&contours, FillRule::NonZero);
        }
        let group = file.entry(dict, "Group");
        let group = group
            .dict()
            .filter(|g| file.entry(g, "S").name() == Some("Transparency"));
        let mut layer = false;
        if let Some(group) = group {
            let s = &self.state;
            let apart = matches!(file.entry(group, "I"), Object::Bool(true));
            let plain = s.fill_alpha == 1. && s.blend == Blend::Normal && s.soft.is_none();
            if let (true, Some(surface)) = (!alone && (apart || !plain), &mut self.surface) {
                let area = self.state.clip.area;
                if !file.budget.spend(area.width() * area.height() * 4) {
                    return;
                }
                surface.begin(area, !apart);
                self.spend(area.width() * area.height(), MIXED);
                layer = true;
            }
            if layer || alone {
                self.state.fill_alpha = 1.;
                self.state.stroke_alpha = 1.;
                self.state.blend = Blend::Normal;
                self.state.soft = None;
            }
        }
        if let Some(frame) = self.frames.last_mut() {
            (frame.base, frame.layer) = (base, layer);
        }
    }

    fn picture(&mut self, picture: &Picture) {
        self.spend(picture.width.saturating_mul(picture.height), PLAIN);
        let mut place = self.state.map;
        let [a, b, c, d, ..] = place.0;
        // An upright picture covers whole pixels, so that one cut into strips has no gaps.
        let still = |v: f64| v.abs() < 1e-3;
        if (still(b) && still(c)) || (still(a) && still(d)) {
            let [x0, y0, x1, y1] = place.bounds([0., 0., 1., 1.]);
            let near = |v: f64| {
                if (v - v.round()).abs() < 0.02 {
                    v.round()
                } else {
                    v
                }
            };
            let (nx0, ny0) = (near(x0).floor(), near(y0).floor());
            let (nx1, ny1) = (near(x1).ceil().max(nx0 + 1.), near(y1).ceil().max(ny0 + 1.));
            let wide = (nx1 - nx0) / (x1 - x0).max(1e-6);
            let high = (ny1 - ny0) / (y1 - y0).max(1e-6);
            let grow = Matrix([wide, 0., 0., high, nx0 - x0 * wide, ny0 - y0 * high]);
            place = place.then(grow);
        }
        let color = self.state.fill.rgb;
        let Some(sampler) = Sampler::new(picture, place, color) else {
            return;
        };
        let steps = [
            Step::Move(0., 0.),
            Step::Line(1., 0.),
            Step::Line(1., 1.),
            Step::Line(0., 1.),
        ];
        let read = |x: i32, y: i32| sampler.at(x, y);
        let s = &self.state;
        let paint = Paint {
            source: Source::Each(&read),
            alpha: s.fill_alpha,
            blend: s.blend,
            soft: s.soft.as_deref(),
        };
        if let Some(surface) = &mut self.surface {
            surface.fill(&filled(&steps, place), FillRule::NonZero, &s.clip, &paint);
        }
    }
    /// A small picture in the middle of the operators.
    fn inline(&mut self, lexer: &mut Lexer<'_>) {
        let mut dict = Dict::default();
        loop {
            match lexer.next(false) {
                Some(Token::Value(Object::Name(key))) => {
                    if let Some(Token::Value(v)) = lexer.next(false) {
                        dict.0.insert(key, v);
                    }
                }
                Some(Token::Word(b"ID")) => break,
                Some(_) => {}
                None => return,
            }
        }
        let from = (lexer.at + 1).min(lexer.data.len());
        // The data end where `EI` stands alone and something sensible follows.
        let mut at = from;
        let end = loop {
            let rest = &lexer.data[at.min(lexer.data.len())..];
            let Some(n) = rest.windows(2).position(|w| w == b"EI") else {
                break lexer.data.len();
            };
            let place = at + n;
            let before = place == from || is_space(lexer.data[place - 1]);
            let next = lexer.data.get(place + 2..).unwrap_or_default();
            let text = next
                .iter()
                .take(12)
                .all(|b| matches!(b, 9 | 10 | 13 | 32..=126));
            if before && next.first().is_none_or(|b| is_space(*b)) && text {
                lexer.at = place + 2;
                break place;
            }
            at = place + 2;
        };
        if end == lexer.data.len() {
            lexer.at = end;
        }
        if self.surface.is_none() || self.is_hidden() {
            return;
        }
        let stream = Stream {
            dict,
            data: Bytes::Own(lexer.data[from..end].into()),
            id: (0, 0),
        };
        let resources = self.resources();
        let picture = Picture::read(&self.shared.file, &stream, resources.as_deref());
        if let Some(picture) = picture {
            self.picture(&picture);
        }
    }

    fn next_line(&mut self, x: f64, y: f64) {
        self.line = Matrix([1., 0., 0., 1., x, y]).then(self.line);
        self.text = self.line;
    }
    fn go(&mut self, x: f64, y: f64) {
        self.text = Matrix([1., 0., 0., 1., x, y]).then(self.text);
    }
    fn show(&mut self, item: &Object) {
        let Some(font) = self.state.font.clone() else {
            return;
        };
        let down = font.is_vertical();
        if let Some(back) = item.number() {
            let by = -back / 1000. * self.state.size;
            if down {
                self.go(0., by);
            } else {
                self.go(by * self.state.wide, 0.);
            }
            return;
        }
        let Some(text) = item.text() else { return };
        if !self
            .shared
            .file
            .budget
            .spend(text.len().saturating_mul(192))
        {
            return;
        }
        let mut chars = Vec::new();
        font.chars(text, |c| chars.push(c));
        for (i, c) in chars.into_iter().enumerate() {
            if i % 256 == 0 && !self.shared.file.budget.spend(0) {
                return;
            }
            let s = &self.state;
            let (size, wide) = (s.size, s.wide);
            let own = Matrix([size * wide, 0., 0., size, 0., s.rise]).then(self.text);
            let more = s.between + if c.space { s.words } else { 0. };
            let (x, y) = if down {
                (0., c.advance * size + more)
            } else {
                ((c.advance * size + more) * wide, 0.)
            };
            let own = Matrix([1., 0., 0., 1., -c.from[0], -c.from[1]]).then(own);
            if !self.is_hidden() {
                if self.letters.is_some() {
                    self.letter(&font, &c, own);
                }
                if let (Some(pages), super::font::Glyph::Page(code)) = (&font.pages, &c.glyph) {
                    self.small_page(&font, pages, *code, own);
                } else if self.surface.is_some() {
                    self.glyph(&font, &c, own);
                }
            }
            self.go(x, y);
        }
    }
    fn letter(&mut self, font: &Font, c: &super::font::Char, own: Matrix) {
        let whole = own.then(self.state.map);
        let [low, high] = [font.height[1], font.height[0]];
        let wide = if c.advance > 0. { c.advance } else { 1. };
        let place = whole.bounds([0., low, wide, high]);
        // What a marked part says stands for all of its letters. The first one has it.
        let mut text = c.text.clone();
        if let Some(says) = self.marked.iter_mut().rev().find_map(|m| m.1.as_mut()) {
            text = std::mem::take(says);
        }
        let [a, b, ..] = whole.0;
        let long = a.hypot(b).max(1e-9);
        if let Some(letters) = &mut self.letters {
            letters.push(Letter {
                text,
                place,
                along: (a / long, b / long),
            });
        }
    }
    /// A glyph that is drawn with the operators of a page.
    fn small_page(&mut self, font: &Font, pages: &super::font::Pages, code: u8, own: Matrix) {
        if self.surface.is_none() || self.frames.len() >= MAX_FRAMES || self.state.mode == 3 {
            return;
        }
        if self.drawn >= MAX_LETTERS {
            return;
        }
        let shared = Arc::clone(&self.shared);
        let file = &shared.file;
        let Some(stream) = pages.of(code).map(|o| file.get(o)) else {
            return;
        };
        let Some(stream) = stream.stream() else {
            return;
        };
        let resources = file.get(&pages.resources).dict().cloned().map(Arc::new);
        let Some(resources) = resources.or(self.resources()) else {
            return;
        };
        let _ = font;
        let (text, line) = (self.text, self.line);
        let count = self.frames.len();
        let values = std::mem::take(&mut self.values);
        self.push(file.data_of(stream).into(), resources);
        self.state.map = Matrix(pages.matrix).then(own).then(self.state.map);
        self.state.stroke = self.state.fill.clone();
        self.drawn += 1;
        self.run(count);
        self.drawn -= 1;
        self.values = values;
        (self.text, self.line) = (text, line);
    }
    fn glyph(&mut self, font: &Font, c: &super::font::Char, own: Matrix) {
        let mode = self.state.mode;
        let Some((shape, narrow)) = font.shape(&c.glyph, c.advance) else {
            return;
        };
        let own = Matrix([narrow.into(), 0., 0., 1., 0., 0.]).then(own);
        let whole = own.then(self.state.map);
        match shape {
            Shape::Outline(steps) => {
                let contours = filled(&steps, whole);
                if matches!(mode, 0 | 2 | 4 | 6) {
                    self.contours(&contours, FillRule::NonZero, false);
                }
                if matches!(mode, 1 | 2 | 5 | 6) {
                    let to = |x: f32, y: f32| {
                        let (x, y) = own.apply(x.into(), y.into());
                        (x as f32, y as f32)
                    };
                    let mut lines = Vec::with_capacity(steps.len() + 8);
                    for step in steps.iter() {
                        // The contours of a letter are closed without saying it.
                        if matches!(step, Step::Move(..)) {
                            lines.push(CLOSE);
                        }
                        lines.push(match *step {
                            Step::Move(x, y) => {
                                let (x, y) = to(x, y);
                                Step::Move(x, y)
                            }
                            Step::Line(x, y) => {
                                let (x, y) = to(x, y);
                                Step::Line(x, y)
                            }
                            Step::Curve([a, b, c, d, x, y]) => {
                                let ((a, b), (c, d), (x, y)) = (to(a, b), to(c, d), to(x, y));
                                Step::Curve([a, b, c, d, x, y])
                            }
                        });
                    }
                    lines.push(CLOSE);
                    let steps = lines;
                    let contours = stroked(&steps, self.state.map, &self.state.pen);
                    self.contours(&contours, FillRule::NonZero, true);
                }
                if mode >= 4 {
                    self.text_clip.get_or_insert_default().extend(contours);
                }
            }
            Shape::Mask(mask) if matches!(mode, 0 | 1 | 2 | 4 | 5 | 6) => {
                let [left, top, pixel] = mask.place;
                let (w, h) = (mask.width as f32 * pixel, mask.height as f32 * pixel);
                // The unit square of a picture, whose bottom is 0.
                let place = Matrix([w.into(), 0., 0., h.into(), left.into(), f64::from(top - h)])
                    .then(whole);
                let picture = Picture {
                    width: mask.width,
                    height: mask.height,
                    pixels: super::image::Pixels::Stencil(mask.data.clone()),
                    mask: None,
                    smooth: true,
                };
                let ink = if mode == 1 || mode == 5 {
                    self.state.stroke.rgb
                } else {
                    self.state.fill.rgb
                };
                let Some(sampler) = Sampler::new(&picture, place, ink) else {
                    return;
                };
                let read = |x: i32, y: i32| sampler.at(x, y);
                let s = &self.state;
                let paint = Paint {
                    source: Source::Each(&read),
                    alpha: s.fill_alpha,
                    blend: s.blend,
                    soft: s.soft.as_deref(),
                };
                let area = Area::around(place.bounds([0., 0., 1., 1.]));
                if let Some(surface) = &mut self.surface {
                    surface.cover(area, &s.clip, &paint);
                }
            }
            Shape::Mask(_) => {}
        }
    }
}
