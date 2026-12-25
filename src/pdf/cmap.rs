//! Which character or glyph each code of a text is, when codes have more than one byte.
use super::object::{Lexer, Object, Token};
use std::collections::HashMap;

/// Entries of one map.
const MAX_ENTRIES: usize = 1 << 18;

#[derive(Clone, Debug, Default)]
pub(super) struct Map {
    /// Length in bytes, first and last code.
    spaces: Vec<(usize, u32, u32)>,
    /// First and last code, and the number of the first.
    numbers: Vec<(u32, u32, u32)>,
    texts: HashMap<u32, String>,
    runs: Vec<(u32, u32, Vec<u16>)>,
    pub vertical: bool,
    /// The map this one goes on from.
    pub base: Option<String>,
}

fn code(text: &[u8]) -> u32 {
    text.iter().fold(0, |v, b| v << 8 | u32::from(*b))
}
fn units(text: &[u8]) -> Vec<u16> {
    match text {
        [one] => vec![u16::from(*one)],
        _ => text
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect(),
    }
}

impl Map {
    /// Two bytes for each number, which is what most files use.
    pub fn identity(vertical: bool) -> Self {
        Self {
            spaces: vec![(2, 0, 0xffff)],
            numbers: vec![(0, 0xffff, 0)],
            vertical,
            ..Self::default()
        }
    }
    pub fn read(data: &[u8]) -> Self {
        let mut map = Self::default();
        let mut lexer = Lexer::new(data, 0);
        let mut last: Vec<Object> = Vec::new();
        let mut kind: &[u8] = b"";
        while let Some(token) = lexer.next(false) {
            if map.numbers.len() + map.texts.len() + map.runs.len() > MAX_ENTRIES {
                break;
            }
            match token {
                Token::Word(word) => {
                    match word {
                        b"begincodespacerange"
                        | b"begincidrange"
                        | b"begincidchar"
                        | b"beginbfrange"
                        | b"beginbfchar" => {
                            kind = word;
                        }
                        b"usecmap" => {
                            map.base = last.last().and_then(Object::name).map(str::to_owned);
                        }
                        b"def" => {
                            if let [.., Object::Name(key), Object::Int(v)] = last.as_slice() {
                                map.vertical |= &**key == "WMode" && *v == 1;
                            }
                        }
                        _ => kind = b"",
                    }
                    last.clear();
                }
                Token::Value(v) => {
                    last.push(v);
                    if map.entry(kind, &last) {
                        last.clear();
                    }
                }
            }
        }
        map.numbers.sort_unstable();
        map.runs.sort_unstable();
        map
    }
    /// Whether the values were a whole entry.
    fn entry(&mut self, kind: &[u8], last: &[Object]) -> bool {
        use Object::{Int, List, Text};
        match (kind, last) {
            (b"begincodespacerange", [Text(a), Text(b)]) => {
                self.spaces.push((a.len().clamp(1, 4), code(a), code(b)));
            }
            (b"begincidrange", [Text(a), Text(b), Int(n)]) => {
                self.numbers.push((code(a), code(b), *n as u32));
            }
            (b"begincidchar", [Text(a), Int(n)]) => {
                self.numbers.push((code(a), code(a), *n as u32));
            }
            (b"beginbfchar", [Text(a), Text(to)]) => {
                let text = String::from_utf16_lossy(&units(to));
                self.texts.insert(code(a), text);
            }
            (b"beginbfchar", [Text(_), Object::Name(_)]) => {}
            (b"beginbfrange", [Text(a), Text(b), Text(to)]) => {
                self.runs.push((code(a), code(b), units(to)));
            }
            (b"beginbfrange", [Text(a), Text(_), List(list)]) => {
                for (n, to) in list.iter().enumerate() {
                    if let Text(to) = to {
                        let text = String::from_utf16_lossy(&units(to));
                        self.texts.insert(code(a).wrapping_add(n as u32), text);
                    }
                }
            }
            (b"", _) => return last.len() > 8,
            _ => return false,
        }
        true
    }
    /// Goes on from another map.
    pub fn onto(mut self, base: Self) -> Self {
        self.spaces.extend(base.spaces);
        self.numbers.extend(base.numbers);
        self.numbers.sort_unstable();
        self
    }
    /// The next code of a text and how many bytes it takes.
    pub fn next(&self, text: &[u8]) -> (u32, usize) {
        for len in 1..=text.len().min(4) {
            let v = code(&text[..len]);
            let fits = |space: &&(usize, u32, u32)| {
                // Each byte stands between those of the first and last code.
                space.0 == len
                    && (0..len).all(|n| {
                        let of = |v: u32| (v >> (8 * n)) & 255;
                        (of(space.1)..=of(space.2)).contains(&of(v))
                    })
            };
            if self.spaces.iter().any(|s| fits(&s)) {
                return (v, len);
            }
        }
        let shortest = self.spaces.iter().map(|s| s.0).min().unwrap_or(2);
        let len = shortest.min(text.len()).max(1);
        (code(&text[..len.min(text.len())]), len)
    }
    pub fn number(&self, code: u32) -> Option<u32> {
        let after = self.numbers.partition_point(|r| r.0 <= code);
        // Ranges may lie inside others. The nearest that holds the code counts.
        let near = self.numbers[..after].iter().rev().take(16);
        near.into_iter()
            .find(|r| code <= r.1)
            .map(|r| r.2.wrapping_add(code - r.0))
    }
    pub fn text(&self, code: u32) -> Option<String> {
        if let Some(text) = self.texts.get(&code) {
            return Some(text.clone());
        }
        let after = self.runs.partition_point(|r| r.0 <= code);
        let near = self.runs[..after].iter().rev().take(16);
        let (first, _, text) = near.into_iter().find(|r| code <= r.1)?;
        let mut text = text.clone();
        let last = text.last_mut()?;
        *last = last.wrapping_add((code - first) as u16);
        Some(String::from_utf16_lossy(&text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_map_gives_numbers_and_texts() {
        let map = Map::read(
            b"/CMapName /X def /WMode 1 def 1 begincodespacerange <00> <7f> <8140> <9ffc> endcodespacerange
            2 begincidrange <20> <7e> 1 <8140> <817e> 633 endcidrange
            1 beginbfchar <21> <00660069> endbfchar
            2 beginbfrange <30> <39> <0030> <40> <41> [<0041> <D83DDE00>] endbfrange",
        );
        assert!(map.vertical);
        assert_eq!(map.next(&[0x81, 0x41, 0x20]), (0x8141, 2));
        assert_eq!(map.next(b" x"), (0x20, 1));
        assert_eq!(map.number(0x8141), Some(634));
        assert_eq!(map.number(0x7f), None);
        assert_eq!(map.text(0x21).as_deref(), Some("fi"));
        assert_eq!(map.text(0x35).as_deref(), Some("5"));
        assert_eq!(map.text(0x41).as_deref(), Some("😀"));
        assert_eq!(map.text(0x50), None);
    }
}
