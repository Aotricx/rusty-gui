//! Pair kerning from the `GPOS` table, which newer fonts have in place of `kern`.
use crate::variation::{Variation, i16_at, u16_at, u32_at};

/// Lookups and subtables of one font that are searched at most.
const MOST: usize = 256;

/// Where the pair subtables of a font begin, grouped by lookup.
#[derive(Clone)]
pub(crate) struct Pairs {
    lookups: Vec<Vec<usize>>,
    /// The store of differences between designs.
    store: Option<usize>,
}
impl Pairs {
    /// Finds the pairs of the `kern` feature.
    pub fn new(data: &[u8], gpos: usize, gdef: Option<usize>) -> Option<Self> {
        let features = gpos + usize::from(u16_at(data, gpos + 6)?);
        let list = gpos + usize::from(u16_at(data, gpos + 8)?);
        let mut wanted: Vec<u16> = Vec::new();
        for n in 0..usize::from(u16_at(data, features)?) {
            let record = features + 2 + n * 6;
            if data.get(record..record + 4)? != b"kern" {
                continue;
            }
            let feature = features + usize::from(u16_at(data, record + 4)?);
            for n in 0..usize::from(u16_at(data, feature + 2)?).min(MOST) {
                let lookup = u16_at(data, feature + 4 + n * 2)?;
                if !wanted.contains(&lookup) && wanted.len() < MOST {
                    wanted.push(lookup);
                }
            }
        }
        wanted.sort_unstable();
        let mut lookups = Vec::new();
        for n in wanted {
            let lookup = list + usize::from(u16_at(data, list + 2 + usize::from(n) * 2)?);
            let kind = u16_at(data, lookup)?;
            let mut tables = Vec::new();
            for n in 0..usize::from(u16_at(data, lookup + 4)?).min(MOST) {
                let table = lookup + usize::from(u16_at(data, lookup + 6 + n * 2)?);
                match kind {
                    2 => tables.push(table),
                    // The table stands further away.
                    9 if u16_at(data, table + 2) == Some(2) => {
                        tables.push(table.checked_add(u32_at(data, table + 4)? as usize)?);
                    }
                    _ => {}
                }
            }
            if !tables.is_empty() {
                lookups.push(tables);
            }
        }
        // The store is there since version 1.3 of the table.
        let store = gdef
            .filter(|&g| u32_at(data, g).is_some_and(|v| v >= 0x0001_0003))
            .and_then(|g| Some(g + u32_at(data, g + 14).filter(|&v| v != 0)? as usize));
        (!lookups.is_empty()).then_some(Self { lookups, store })
    }

    /// What the pair adds to the width of its left glyph, in font units.
    pub fn between(&self, data: &[u8], design: Option<&Variation>, left: u16, right: u16) -> f32 {
        let one = |&table: &usize| self.in_table(data, design, table, left, right);
        // The first table of a lookup that knows the pair decides.
        self.lookups
            .iter()
            .filter_map(|tables| tables.iter().find_map(one))
            .sum()
    }
    fn in_table(
        &self,
        data: &[u8],
        design: Option<&Variation>,
        table: usize,
        left: u16,
        right: u16,
    ) -> Option<f32> {
        let covered = covered(data, table + usize::from(u16_at(data, table + 2)?), left)?;
        let (first, second) = (u16_at(data, table + 4)?, u16_at(data, table + 6)?);
        let size = (first.count_ones() + second.count_ones()) as usize * 2;
        // Where the value stands, and the table its own offsets start from.
        let (value, parent) = if u16_at(data, table)? == 1 {
            let set = table + usize::from(u16_at(data, table + 10 + covered * 2)?);
            let (mut low, mut high) = (0, usize::from(u16_at(data, set)?));
            loop {
                if low >= high {
                    return None;
                }
                let middle = (low + high) / 2;
                let record = set + 2 + middle * (size + 2);
                match u16_at(data, record)?.cmp(&right) {
                    std::cmp::Ordering::Equal => break (record + 2, set),
                    std::cmp::Ordering::Less => low = middle + 1,
                    std::cmp::Ordering::Greater => high = middle,
                }
            }
        } else {
            let class = |at: usize, glyph| {
                Some(usize::from(class(
                    data,
                    table + usize::from(u16_at(data, at)?),
                    glyph,
                )))
            };
            let (a, b) = (class(table + 8, left)?, class(table + 10, right)?);
            let (rows, columns) = (
                u16_at(data, table + 12)?,
                usize::from(u16_at(data, table + 14)?),
            );
            if a >= usize::from(rows) || b >= columns {
                return None;
            }
            (table + 16 + (a * columns + b) * size, table)
        };
        // Only the width of the left glyph counts for text that runs in one line.
        if first & 4 == 0 {
            return Some(0.);
        }
        let before = |bit: u16| (first & (bit - 1)).count_ones() as usize * 2;
        let fixed = f32::from(i16_at(data, value + before(4))?);
        let vary = || {
            let device = usize::from(u16_at(data, value + before(0x40))?);
            let device = parent + Some(device).filter(|d| *d != 0 && first & 0x40 != 0)?;
            // The other kinds correct single pixel sizes.
            if u16_at(data, device + 4)? != 0x8000 {
                return None;
            }
            let (outer, inner) = (u16_at(data, device)?, u16_at(data, device + 2)?);
            design?.delta(data, self.store?, usize::from(outer), usize::from(inner))
        };
        Some(fixed + vary().unwrap_or(0.))
    }
}

/// The place of a glyph in a coverage table.
pub(crate) fn covered(data: &[u8], table: usize, glyph: u16) -> Option<usize> {
    let ranges = u16_at(data, table)? == 2;
    let (mut low, mut high) = (0, usize::from(u16_at(data, table + 2)?));
    while low < high {
        let middle = (low + high) / 2;
        let at = table + 4 + middle * if ranges { 6 } else { 2 };
        let first = u16_at(data, at)?;
        let last = if ranges { u16_at(data, at + 2)? } else { first };
        if glyph < first {
            high = middle;
        } else if glyph > last {
            low = middle + 1;
        } else if ranges {
            return Some(usize::from(u16_at(data, at + 4)?) + usize::from(glyph - first));
        } else {
            return Some(middle);
        }
    }
    None
}
/// The class of a glyph, zero for one that is not listed.
pub(crate) fn class(data: &[u8], table: usize, glyph: u16) -> u16 {
    let find = || {
        if u16_at(data, table)? == 1 {
            let n = glyph.checked_sub(u16_at(data, table + 2)?)?;
            return (n < u16_at(data, table + 4)?)
                .then(|| u16_at(data, table + 6 + usize::from(n) * 2))?;
        }
        let (mut low, mut high) = (0, usize::from(u16_at(data, table + 2)?));
        while low < high {
            let middle = (low + high) / 2;
            let at = table + 4 + middle * 6;
            if glyph < u16_at(data, at)? {
                high = middle;
            } else if glyph > u16_at(data, at + 2)? {
                low = middle + 1;
            } else {
                return u16_at(data, at + 4);
            }
        }
        None
    };
    find().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(words: &[u16]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_be_bytes()).collect()
    }
    /// A table with one `kern` feature whose only lookup holds `pairs`.
    fn table(pairs: &[u16]) -> Vec<u8> {
        let kern = [u16::from_be_bytes(*b"ke"), u16::from_be_bytes(*b"rn")];
        let mut words = vec![1, 0, 0, 10, 24, 1, kern[0], kern[1], 8, 0, 1, 0];
        // The lookup list, its lookup, and the subtable eight bytes into that.
        words.extend([1, 4, 2, 0, 1, 8]);
        words.extend(pairs);
        bytes(&words)
    }

    #[test]
    fn single_pairs_and_classes_are_found() {
        // Glyph 5 before glyph 7 moves 40 units closer.
        let single = table(&[1, 18, 4, 0, 1, 12, 1, 7, (-40i16) as u16, 1, 1, 5]);
        let pairs = Pairs::new(&single, 0, None).unwrap();
        assert_eq!(pairs.between(&single, None, 5, 7), -40.);
        assert_eq!(pairs.between(&single, None, 5, 8), 0.);
        assert_eq!(pairs.between(&single, None, 7, 5), 0.);
        // Glyphs 5 to 6 are class 0, glyph 9 is class 1 on the right.
        let classes = table(&[
            2, 20, 4, 0, 30, 34, 1, 2, 0, 25, // values for classes 0 and 1
            2, 1, 5, 6, 0, // coverage in ranges
            2, 0, // nothing on the left
            1, 9, 1, 1, // from glyph 9, one glyph, class 1
        ]);
        let pairs = Pairs::new(&classes, 0, None).unwrap();
        assert_eq!(pairs.between(&classes, None, 6, 9), 25.);
        assert_eq!(pairs.between(&classes, None, 6, 8), 0.);
        assert_eq!(pairs.between(&classes, None, 4, 9), 0.);
    }

    #[test]
    fn cut_tables_are_harmless() {
        let whole = table(&[1, 18, 4, 0, 1, 12, 1, 7, 40, 1, 1, 5]);
        for n in 0..whole.len() {
            if let Some(pairs) = Pairs::new(&whole[..n], 0, None) {
                assert_eq!(pairs.between(&whole[..n], None, 5, 7), 0.);
            }
        }
    }
}
