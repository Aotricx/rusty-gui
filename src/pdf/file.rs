//! Where the objects of a file are. A file with a broken list of them is searched instead.
use super::budget::Budget;
use super::crypt::{Crypt, Refused};
use super::filter;
use super::object::{Bytes, Dict, Id, Lexer, Object, Stream, Token, is_space};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

/// References that lead to references, and streams whose length is somewhere else.
const MAX_STEPS: u32 = 24;
/// Objects one file can have, as the format says.
const MAX_OBJECTS: u32 = 8_388_607;
/// Objects kept once they were read.
const KEPT: usize = 60_000;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    At(usize, u16),
    /// In the stream with this number, which holds many.
    In(u32),
}

struct Packed {
    data: Vec<u8>,
    /// Number and beginning of each.
    items: Vec<(u32, usize)>,
}

pub(super) struct File {
    pub budget: Arc<Budget>,
    data: Arc<Vec<u8>>,
    places: HashMap<u32, Place>,
    trailer: Dict,
    searched: OnceLock<HashMap<u32, Place>>,
    known: Mutex<HashMap<u32, Object>>,
    packed: Mutex<HashMap<u32, Arc<Packed>>>,
    crypt: Option<Crypt>,
    /// Objects in the middle of being read, so that one that needs itself ends.
    steps: Mutex<u32>,
}

fn hold<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
fn find(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    let first = *what.first()?;
    let mut at = from;
    loop {
        at += data.get(at..)?.iter().position(|b| *b == first)?;
        if data[at..].starts_with(what) {
            return Some(at);
        }
        at += 1;
    }
}
fn find_last(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).rposition(|w| w == what)
}

/// The number and edition in front of `obj`, and where the object itself begins.
fn header(data: &[u8], at: usize) -> Option<(Id, usize)> {
    let mut lexer = Lexer::new(data, at);
    let mut whole = || match lexer.next(false)? {
        Token::Value(Object::Int(v)) => Some(v),
        _ => None,
    };
    let (number, edition) = (whole()?, whole()?);
    lexer.takes(b"obj").then_some(())?;
    let id = (u32::try_from(number).ok()?, edition as u16);
    Some((id, lexer.at))
}

impl File {
    pub fn open(data: Arc<Vec<u8>>, password: &str, budget: Arc<Budget>) -> Result<Self, Refused> {
        // Some files have something else in front, and count from behind it.
        let head = &data[..data.len().min(1024)];
        let base = find(head, b"%PDF-", 0).unwrap_or(0);
        let mut file = Self {
            data,
            places: HashMap::new(),
            trailer: Dict::default(),
            searched: OnceLock::new(),
            known: Mutex::default(),
            packed: Mutex::default(),
            crypt: None,
            steps: Mutex::new(0),
            budget,
        };
        let tail = file.data.len().saturating_sub(2048);
        let start = find_last(&file.data[tail..], b"startxref").and_then(|at| {
            let mut lexer = Lexer::new(&file.data, tail + at + 9);
            lexer.value()?.int()
        });
        if let Some(start) = start.and_then(|v| usize::try_from(v).ok()) {
            file.follow(start, base);
        }
        if !file.budget.exhausted() && !file.is_whole() {
            file.repair();
        }
        let lock = file.get(file.trailer.raw("Encrypt"));
        if let Some(lock) = lock.dict() {
            // The entries of this dictionary are not encrypted, everything after it is.
            let crypt = Crypt::open(&file, lock, password)?;
            hold(&file.known).clear();
            hold(&file.packed).clear();
            let own = match file.trailer.raw("Encrypt") {
                Object::Ref((number, _)) => Some(*number),
                _ => None,
            };
            file.crypt = Some(crypt);
            if let Some(number) = own {
                let lock = Object::Dict(Arc::new(lock.clone()));
                hold(&file.known).insert(number, lock);
            }
            if !file.is_whole() {
                file.repair();
            }
        }
        Ok(file)
    }
    pub fn trailer(&self) -> &Dict {
        &self.trailer
    }
    /// Whether the catalog and its pages can be found, or a password is in the way.
    fn is_whole(&self) -> bool {
        if self.crypt.is_none() && !self.trailer.raw("Encrypt").is_null() {
            return !self.trailer.raw("Root").is_null();
        }
        let root = self.get(self.trailer.raw("Root"));
        root.dict()
            .is_some_and(|root| self.entry(root, "Pages").dict().is_some())
    }

    /// Reads one list of objects after the other, from the newest to the oldest.
    fn follow(&mut self, start: usize, base: usize) {
        let mut next = vec![start];
        let mut seen = HashSet::new();
        while let Some(at) = next.pop() {
            if self.budget.exhausted() {
                break;
            }
            if !seen.insert(at) || seen.len() > 4096 {
                continue;
            }
            let dict = self
                .table(at.saturating_add(base), base)
                .or_else(|| (base > 0).then(|| self.table(at, 0)).flatten());
            let Some(dict) = dict else { continue };
            let place = |key: &str| usize::try_from(dict.raw(key).int()?).ok();
            // What an older reader does not see comes first.
            next.extend(place("Prev"));
            next.extend(place("XRefStm"));
            for (key, value) in dict.0 {
                self.trailer.0.entry(key).or_insert(value);
            }
        }
    }
    fn table(&mut self, at: usize, base: usize) -> Option<Dict> {
        let data = Arc::clone(&self.data);
        let mut lexer = Lexer::new(&data, at);
        if !lexer.takes(b"xref") {
            return self.table_stream(at, base);
        }
        loop {
            match lexer.next(false)? {
                Token::Value(Object::Int(first)) => {
                    let count = lexer.value()?.int()?;
                    let mut first = u32::try_from(first).ok()?;
                    for n in 0..count.max(0) {
                        if !self.budget.spend(64) {
                            return None;
                        }
                        let line = (lexer.next(false)?, lexer.next(false)?, lexer.next(false)?);
                        let (Token::Value(at), Token::Value(edition), Token::Word(kind)) = line
                        else {
                            return None;
                        };
                        let edition = edition.int()?;
                        // A list that says 1 and means 0 is a common mistake.
                        if n == 0 && first == 1 && kind == b"f" && edition == 65535 {
                            first = 0;
                        }
                        let number = first.checked_add(n as u32)?;
                        if kind == b"n" && number <= MAX_OBJECTS {
                            let at = usize::try_from(at.int()?).ok()?;
                            self.places
                                .entry(number)
                                .or_insert(Place::At(at.checked_add(base)?, edition as u16));
                        }
                    }
                }
                Token::Word(b"trailer") => break,
                _ => return None,
            }
        }
        match lexer.value()? {
            Object::Dict(dict) => Some(Arc::unwrap_or_clone(dict)),
            _ => None,
        }
    }
    fn table_stream(&mut self, at: usize, base: usize) -> Option<Dict> {
        let (id, start) = header(&self.data, at)?;
        let object = self.object_at(id, start)?;
        let stream = object.stream()?;
        let dict = stream.dict.clone();
        let list = |key: &str| -> Option<Vec<usize>> {
            let numbers = dict.raw(key).list()?.iter();
            numbers.map(|v| usize::try_from(v.int()?).ok()).collect()
        };
        let widths = list("W")?;
        let [a, b, c] = *widths.first_chunk::<3>()?;
        let one = a.checked_add(b)?.checked_add(c)?;
        if one == 0 || a > 8 || b > 8 || c > 8 {
            return None;
        }
        let size = usize::try_from(dict.raw("Size").int()?).ok()?;
        let index = list("Index").unwrap_or_else(|| vec![0, size]);
        let bytes = self.data_of(stream);
        let mut rows = bytes.chunks_exact(one);
        for part in index.chunks_exact(2) {
            for n in 0..part[1] {
                let Some(row) = rows.next() else { break };
                if !self.budget.spend(64) {
                    return None;
                }
                let whole = |from: usize, len: usize| {
                    row[from..from + len]
                        .iter()
                        .fold(0u64, |v, b| v << 8 | u64::from(*b))
                };
                let kind = if a == 0 { 1 } else { whole(0, a) };
                let Ok(number) = u32::try_from(part[0].checked_add(n)?) else {
                    break;
                };
                if number > MAX_OBJECTS {
                    break;
                }
                let place = match kind {
                    1 => Place::At(
                        (whole(a, b) as usize).checked_add(base)?,
                        whole(a + b, c) as u16,
                    ),
                    2 => Place::In(whole(a, b) as u32),
                    _ => continue,
                };
                self.places.entry(number).or_insert(place);
            }
        }
        Some(dict)
    }

    /// Every object that stands in the file, the last one of a number.
    fn search(&self) -> &HashMap<u32, Place> {
        self.searched.get_or_init(|| {
            let mut out = HashMap::new();
            let data = &self.data;
            let mut at = 0;
            while let Some(word) = find(data, b"obj", at) {
                if !self.budget.spend(0) {
                    break;
                }
                at = word + 3;
                // Backwards over the edition and the number.
                let over = |from: usize, yes: fn(u8) -> bool| {
                    let len = data[..from].iter().rev().take_while(|b| yes(**b)).count();
                    from - len
                };
                let digit = |b: u8| b.is_ascii_digit();
                let edition = over(over(word, is_space), digit);
                let gap = over(edition, is_space);
                let number = over(gap, digit);
                if gap == edition || number == gap {
                    continue;
                }
                if let Some(((n, edition), _)) = header(data, number) {
                    if n <= MAX_OBJECTS {
                        if !self.budget.spend(128) {
                            break;
                        }
                        out.insert(n, Place::At(number, edition));
                    }
                }
            }
            out
        })
    }
    /// Uses what stands in the file instead of its list.
    fn repair(&mut self) {
        let found = self.search().clone();
        self.places = found;
        hold(&self.known).clear();
        hold(&self.packed).clear();
        let data = Arc::clone(&self.data);
        let mut at = 0;
        while let Some(word) = find(&data, b"trailer", at) {
            if self.budget.exhausted() {
                return;
            }
            at = word + 7;
            if let Some(Object::Dict(dict)) = Lexer::new(&data, at).value() {
                for (key, value) in Arc::unwrap_or_clone(dict).0 {
                    self.trailer.0.insert(key, value);
                }
            }
        }
        let mut numbers: Vec<u32> = self.places.keys().copied().collect();
        numbers.sort_unstable();
        let mut catalog = None;
        for number in numbers {
            if self.budget.exhausted() {
                return;
            }
            let object = self.load(number);
            let Some(dict) = object.dict() else { continue };
            match dict.raw("Type").name() {
                Some("Catalog") => catalog = Some(number),
                Some("XRef") => {
                    for key in ["Root", "Encrypt", "ID", "Info"] {
                        if let Some(v) = dict.0.get(key) {
                            self.trailer.0.insert(key.into(), v.clone());
                        }
                    }
                }
                Some("ObjStm") if self.trailer.raw("Encrypt").is_null() => {
                    if let Some(packed) = self.packed(number) {
                        for (inside, _) in &packed.items {
                            self.places.entry(*inside).or_insert(Place::In(number));
                        }
                    }
                }
                _ => {}
            }
        }
        if self.get(self.trailer.raw("Root")).dict().is_none() {
            // The catalog may itself be packed away.
            let packed: Vec<u32> = self
                .places
                .iter()
                .filter(|(_, p)| matches!(p, Place::In(_)))
                .map(|(n, _)| *n)
                .collect();
            let catalog = catalog.or_else(|| {
                packed.into_iter().find(|n| {
                    let object = self.load(*n);
                    object.dict().and_then(|d| d.raw("Type").name()) == Some("Catalog")
                })
            });
            if let Some(number) = catalog {
                self.trailer
                    .0
                    .insert("Root".into(), Object::Ref((number, 0)));
            }
        }
    }

    /// The object itself, whatever refers to it.
    pub fn get(&self, object: &Object) -> Object {
        if !self.budget.spend(0) {
            return Object::Null;
        }
        let mut object = object.clone();
        for _ in 0..MAX_STEPS {
            let Object::Ref((number, _)) = object else {
                return object;
            };
            object = self.load(number);
        }
        Object::Null
    }
    pub fn entry(&self, dict: &Dict, key: &str) -> Object {
        self.get(dict.raw(key))
    }
    fn load(&self, number: u32) -> Object {
        if let Some(known) = hold(&self.known).get(&number) {
            return known.clone();
        }
        {
            let mut steps = hold(&self.steps);
            if *steps >= MAX_STEPS {
                self.budget.fail();
                return Object::Null;
            }
            *steps += 1;
        }
        let object = match self.places.get(&number).copied() {
            Some(place) => self.read(number, place).or_else(|| {
                // The list points somewhere else. What stands in the file is right.
                let found = self.search().get(&number).copied()?;
                (found != place).then(|| self.read(number, found))?
            }),
            None => None,
        };
        *hold(&self.steps) -= 1;
        let object = object.unwrap_or_default();
        let mut known = hold(&self.known);
        if known.len() >= KEPT {
            known.clear();
        }
        known.insert(number, object.clone());
        object
    }
    fn read(&self, number: u32, place: Place) -> Option<Object> {
        match place {
            Place::At(at, _) => {
                let (id, start) = header(&self.data, at)?;
                (id.0 == number).then_some(())?;
                self.object_at(id, start)
            }
            Place::In(stream) => {
                let packed = self.packed(stream)?;
                let (_, at) = packed.items.iter().find(|(n, _)| *n == number)?;
                Lexer::new(&packed.data, *at).value()
            }
        }
    }
    fn packed(&self, number: u32) -> Option<Arc<Packed>> {
        if let Some(known) = hold(&self.packed).get(&number) {
            return Some(Arc::clone(known));
        }
        if matches!(self.places.get(&number)?, Place::In(_)) {
            return None;
        }
        let object = self.load(number);
        let stream = object.stream()?;
        let first = usize::try_from(self.entry(&stream.dict, "First").int()?).ok()?;
        let count = self.entry(&stream.dict, "N").int()?;
        let data = self.data_of(stream);
        let mut items = Vec::new();
        let mut lexer = Lexer::new(&data, 0);
        for _ in 0..count {
            let (Some(number), Some(at)) = (lexer.value(), lexer.value()) else {
                break;
            };
            let (number, at) = (number.int()?, at.int()?);
            if !self.budget.spend(16) {
                return None;
            }
            items.push((
                u32::try_from(number).ok()?,
                first.checked_add(usize::try_from(at).ok()?)?,
            ));
        }
        let packed = Arc::new(Packed { data, items });
        hold(&self.packed).insert(number, Arc::clone(&packed));
        Some(packed)
    }
    fn object_at(&self, id: Id, start: usize) -> Option<Object> {
        let mut lexer = Lexer::new(&self.data, start);
        let object = match lexer.next(true)? {
            Token::Value(v) => v,
            Token::Word(_) => Object::Null,
        };
        if let Object::Dict(dict) = &object {
            if lexer.takes(b"stream") {
                // One end of line, in any of its forms.
                if lexer.peek() == Some(13) {
                    lexer.at += 1;
                }
                if lexer.peek() == Some(10) {
                    lexer.at += 1;
                }
                let from = lexer.at;
                let len = self.entry(dict, "Length").int();
                let end = len
                    .and_then(|len| from.checked_add(usize::try_from(len).ok()?))
                    .filter(|end| {
                        *end <= self.data.len() && Lexer::new(&self.data, *end).takes(b"endstream")
                    })
                    .or_else(|| {
                        let end = find(&self.data, b"endstream", from)
                            .or_else(|| find(&self.data, b"endobj", from))
                            .unwrap_or(self.data.len());
                        // The end of the line before it does not count.
                        let mut end = end;
                        if end > from && self.data[end - 1] == 10 {
                            end -= 1;
                        }
                        if end > from && self.data[end - 1] == 13 {
                            end -= 1;
                        }
                        Some(end)
                    })?;
                return Some(Object::Stream(Arc::new(Stream {
                    dict: self.opened_dict(id, dict),
                    data: Bytes::File(from, end),
                    id,
                })));
            }
        }
        Some(self.opened(id, object))
    }
    /// The object with its texts decrypted.
    fn opened(&self, id: Id, object: Object) -> Object {
        let Some(crypt) = &self.crypt else {
            return object;
        };
        match object {
            Object::Text(text) => Object::Text(crypt.text(id, &text).into()),
            Object::List(list) => Object::List(Arc::new(
                list.iter().map(|v| self.opened(id, v.clone())).collect(),
            )),
            Object::Dict(dict) => Object::Dict(Arc::new(self.opened_dict(id, &dict))),
            other => other,
        }
    }
    fn opened_dict(&self, id: Id, dict: &Dict) -> Dict {
        if self.crypt.is_none() {
            return dict.clone();
        }
        let entries = dict.0.iter();
        Dict(
            entries
                .map(|(k, v)| (k.clone(), self.opened(id, v.clone())))
                .collect(),
        )
    }
    /// The bytes of a stream as the file has them, decrypted.
    pub fn raw(&self, stream: &Stream) -> Vec<u8> {
        let length = match &stream.data {
            Bytes::Own(data) => data.len(),
            Bytes::File(from, to) => to.saturating_sub(*from),
        };
        if !self.budget.spend(length) {
            return Vec::new();
        }
        match &stream.data {
            Bytes::Own(data) => data.to_vec(),
            Bytes::File(from, to) => {
                let data = self.data.get(*from..*to).unwrap_or_default();
                // A stream that says `Identity` for itself is not encrypted.
                let own = self.entry(&stream.dict, "Filter");
                let first = own.list().and_then(|l| l.first()).unwrap_or(&own);
                match &self.crypt {
                    Some(crypt) if first.name() != Some("Crypt") => {
                        crypt.stream(stream.id, &stream.dict, data)
                    }
                    _ => data.to_vec(),
                }
            }
        }
    }
    /// The bytes of a stream with all its filters undone. A picture stays as it is.
    pub fn data_of(&self, stream: &Stream) -> Vec<u8> {
        filter::undo(self, stream).0
    }
}
