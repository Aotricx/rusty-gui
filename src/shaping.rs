//! Letters that join and marks that sit on them: the `GSUB` and `GPOS` tables of a font, for
//! Arabic, Hebrew and the other scripts written from right to left.
//!
//! Every lookup type of both tables is followed. Without joining forms in `GSUB`, the
//! presentation forms that Unicode keeps for old fonts take their place.

use crate::pairs::{class, covered};
use crate::text::arabic::{Form, Script};
use crate::variation::{Variation, i16_at, u16_at, u32_at};

/// Lookups a text may start inside each other.
const MAX_DEPTH: usize = 6;
/// Characters one context rule looks at.
const MAX_CONTEXT: usize = 64;

const BASE: u16 = 1;
const LIGATURE: u16 = 2;
const MARK: u16 = 3;

/// A character on its way to a glyph.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Letter {
    pub ch: char,
    /// The letter with marks it belongs to.
    pub part: usize,
    /// The last one, when two letters became one.
    pub through: usize,
    pub form: Form,
}

/// A glyph with its place in font units.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Glyph {
    pub id: u16,
    /// The first and last [`Letter::part`] it stands for.
    pub first: usize,
    pub last: usize,
    pub advance: f32,
    /// From where the pen is. Up is positive.
    pub x: f32,
    pub y: f32,
    form: Form,
    /// Whether the character it began as is a mark, for fonts that do not say.
    mark: bool,
    /// The ligature this glyph is, or the one a mark sits on, and which of its letters.
    ligature: u32,
    letters: u8,
    letter: u8,
    joint: Option<Joint>,
}

#[derive(Debug, Clone, Copy)]
enum Joint {
    /// A mark on the glyph with this index.
    Mark(usize),
    /// A stroke that goes on at the height of the glyph with this index.
    Stroke(usize),
}

/// The lookups of one script in one font.
#[derive(Debug, Clone, Default)]
pub(crate) struct Plan {
    substitutions: Vec<(Option<Form>, Vec<u16>)>,
    positions: Vec<u16>,
    has_forms: bool,
    has_marks: bool,
}

/// Where the tables of one font are.
#[derive(Clone, Copy)]
pub(crate) struct Tables<'a> {
    pub data: &'a [u8],
    pub gsub: Option<usize>,
    pub gpos: Option<usize>,
    pub gdef: Option<usize>,
    pub design: Option<&'a Variation>,
}

fn at16(data: &[u8], at: usize) -> Option<usize> {
    u16_at(data, at).map(usize::from)
}

/// A table that stands `distance` after `from`, where zero is none.
fn after(from: usize, distance: usize) -> Option<usize> {
    (distance != 0).then(|| from + distance)
}

impl Tables<'_> {
    pub(crate) fn plan(&self, script: Script) -> Plan {
        let mut plan = Plan::default();
        if let Some(gsub) = self.gsub {
            let features = self.features(gsub, script).unwrap_or_default();
            let mut stage = |form: Option<Form>, tags: &[&[u8; 4]]| {
                let lookups = self.lookups(gsub, &features, tags);
                if !lookups.is_empty() {
                    plan.has_forms |= form.is_some_and(|f| f != Form::Isolated);
                    plan.substitutions.push((form, lookups));
                }
            };
            if script.joins() {
                stage(None, &[b"ccmp", b"locl"]);
                stage(Some(Form::Isolated), &[b"isol"]);
                stage(Some(Form::Final), &[b"fina"]);
                stage(Some(Form::Medial), &[b"medi"]);
                stage(Some(Form::Initial), &[b"init"]);
                stage(None, &[b"rlig"]);
                stage(None, &[b"calt"]);
                stage(None, &[b"rclt", b"liga", b"clig", b"mset"]);
            } else {
                stage(
                    None,
                    &[
                        b"ccmp", b"locl", b"rlig", b"calt", b"rclt", b"liga", b"clig",
                    ],
                );
            }
        }
        if let Some(gpos) = self.gpos {
            let features = self.features(gpos, script).unwrap_or_default();
            plan.has_marks = !self.lookups(gpos, &features, &[b"mark"]).is_empty();
            plan.positions = self.lookups(
                gpos,
                &features,
                &[
                    b"kern", b"mark", b"mkmk", b"curs", b"dist", b"abvm", b"blwm",
                ],
            );
        }
        plan
    }

    /// The features a table has for a script in its usual language.
    fn features(&self, table: usize, script: Script) -> Option<Vec<usize>> {
        let data = self.data;
        let scripts = table + at16(data, table + 4)?;
        let find = |tag: &[u8; 4]| {
            (0..at16(data, scripts)?)
                .map(|n| scripts + 2 + n * 6)
                .find(|&r| data.get(r..r + 4) == Some(tag))
                .and_then(|r| Some(scripts + at16(data, r + 4)?))
        };
        let script = find(script.tag()).or_else(|| find(b"DFLT"))?;
        let language = match after(script, at16(data, script)?) {
            Some(language) => language,
            None => {
                script + at16(data, script + 8).filter(|_| at16(data, script + 2) != Some(0))?
            }
        };
        let required = at16(data, language + 2)?;
        let mut features = Vec::new();
        if required != 0xFFFF {
            features.push(required);
        }
        for n in 0..at16(data, language + 4)? {
            features.push(at16(data, language + 6 + n * 2)?);
        }
        Some(features)
    }

    /// The lookups of the features with one of `tags`, in the order of the font.
    fn lookups(&self, table: usize, features: &[usize], tags: &[&[u8; 4]]) -> Vec<u16> {
        let data = self.data;
        let mut out = Vec::new();
        let mut read = |feature: usize| {
            let list = table + at16(data, table + 6)?;
            let record = list + 2 + feature * 6;
            let tag = data.get(record..record + 4)?;
            if feature < at16(data, list)? && tags.iter().any(|t| t.as_slice() == tag) {
                let feature = list + at16(data, record + 4)?;
                for n in 0..at16(data, feature + 2)? {
                    out.push(u16_at(data, feature + 4 + n * 2)?);
                }
            }
            Some(())
        };
        for &feature in features {
            read(feature);
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Sets a word, in the order it is read. `glyph` finds the glyph of a character and
    /// `advance` its width. The result has the order of the letters too; the advances and
    /// offsets are those of a word that is drawn from left to right, last glyph first when `rtl`.
    /// `middle` is where the middle of the outline of a glyph is.
    pub(crate) fn shape(
        &self,
        plan: &Plan,
        letters: &[Letter],
        rtl: bool,
        glyph: impl Fn(char) -> u16,
        advance: impl Fn(u16) -> f32,
        middle: impl Fn(u16) -> Option<f32>,
    ) -> Vec<Glyph> {
        let mut letters = letters.to_vec();
        crate::text::arabic::compose(&mut letters, plan.has_marks, |c| glyph(c) != 0);
        if !plan.has_forms {
            crate::text::arabic::present(&mut letters, |c| glyph(c) != 0);
        }
        let glyphs: Vec<Glyph> = letters
            .iter()
            .map(|l| Glyph {
                id: glyph(l.ch),
                first: l.part,
                last: l.through,
                form: l.form,
                mark: crate::text::arabic::is_mark(l.ch),
                ..Glyph::default()
            })
            .collect();
        let classes = self.gdef.and_then(|g| after(g, at16(self.data, g + 4)?));
        let kinds = self.gdef.and_then(|g| after(g, at16(self.data, g + 10)?));
        let version = self.gdef.and_then(|g| u32_at(self.data, g)).unwrap_or(0);
        let mut word = Word {
            data: self.data,
            list: 0,
            positions: false,
            rtl,
            classes,
            kinds,
            sets: (self.gdef.filter(|_| version >= 0x0001_0002))
                .and_then(|g| after(g, at16(self.data, g + 12)?)),
            store: (self.gdef.filter(|_| version >= 0x0001_0003))
                .and_then(|g| after(g, u32_at(self.data, g + 14)? as usize)),
            design: self.design,
            // A font may start lookups from lookups; this ends one that goes in circles.
            work: 256 + glyphs.len() * 512,
            room: 64 + glyphs.len() * 16,
            ligatures: 0,
            glyphs,
        };
        let list = |table: usize| Some(table + at16(self.data, table + 8)?);
        if let Some(list) = self.gsub.and_then(list) {
            word.list = list;
            for (form, lookups) in &plan.substitutions {
                for &lookup in lookups {
                    word.run(lookup, *form);
                }
            }
        }
        for g in &mut word.glyphs {
            g.advance = advance(g.id);
        }
        if let Some(list) = self.gpos.and_then(list) {
            word.list = list;
            word.positions = true;
            for &lookup in &plan.positions {
                word.run(lookup, None);
            }
        }
        word.finish(plan.has_marks, middle);
        word.glyphs
    }
}

struct Lookup {
    at: usize,
    kind: u16,
    flags: u16,
    /// Marks that count, when the lookup names a set of them.
    set: Option<usize>,
}

/// What the numbers in a context rule stand for.
#[derive(Clone, Copy)]
enum By {
    Glyph,
    /// Classes of the table at this place.
    Class(usize),
    /// Distances to coverage tables from this place.
    Coverage(usize),
}

/// Numbers of a context rule: where they stand, how many, and what they mean.
type Pattern = (usize, usize, By);

struct Word<'a> {
    data: &'a [u8],
    /// The lookup list in use.
    list: usize,
    positions: bool,
    rtl: bool,
    classes: Option<usize>,
    kinds: Option<usize>,
    sets: Option<usize>,
    store: Option<usize>,
    design: Option<&'a Variation>,
    work: usize,
    room: usize,
    ligatures: u32,
    glyphs: Vec<Glyph>,
}

impl Word<'_> {
    fn class(&self, at: usize) -> u16 {
        let g = &self.glyphs[at];
        match self.classes {
            Some(table) => class(self.data, table, g.id),
            None if g.mark => MARK,
            None if g.letters > 1 => LIGATURE,
            None => BASE,
        }
    }

    fn lookup(&self, number: u16) -> Option<Lookup> {
        let data = self.data;
        let number = usize::from(number);
        if number >= at16(data, self.list)? {
            return None;
        }
        let at = self.list + at16(data, self.list + 2 + number * 2)?;
        let flags = u16_at(data, at + 2)?;
        let set = if flags & 0x10 != 0 {
            let count = at16(data, at + 4)?;
            let set = at16(data, at + 6 + count * 2)?;
            self.sets.and_then(|sets| {
                (set < at16(data, sets + 2)?)
                    .then(|| Some(sets + u32_at(data, sets + 4 + set * 4)? as usize))?
            })
        } else {
            None
        };
        Some(Lookup {
            at,
            kind: u16_at(data, at)?,
            flags,
            set,
        })
    }

    /// The subtables of a lookup with their real kind.
    fn table(&self, lookup: &Lookup, n: usize) -> Option<(usize, u16)> {
        let table = lookup.at + at16(self.data, lookup.at + 6 + n * 2)?;
        if lookup.kind == if self.positions { 9 } else { 7 } {
            let kind = u16_at(self.data, table + 2)?;
            return Some((table + u32_at(self.data, table + 4)? as usize, kind));
        }
        Some((table, lookup.kind))
    }

    /// Whether a lookup passes over this glyph.
    fn skips(&self, lookup: &Lookup, at: usize) -> bool {
        let flags = lookup.flags;
        if flags & 0xFF1E == 0 {
            return false;
        }
        match self.class(at) {
            BASE => flags & 2 != 0,
            LIGATURE => flags & 4 != 0,
            MARK => {
                flags & 8 != 0
                    || flags & 0x10 != 0
                        && lookup
                            .set
                            .is_none_or(|set| covered(self.data, set, self.glyphs[at].id).is_none())
                    || flags >> 8 != 0
                        && self
                            .kinds
                            .is_none_or(|t| class(self.data, t, self.glyphs[at].id) != flags >> 8)
            }
            _ => false,
        }
    }
    fn next(&self, lookup: &Lookup, at: usize) -> Option<usize> {
        (at + 1..self.glyphs.len()).find(|&i| !self.skips(lookup, i))
    }
    fn previous(&self, lookup: &Lookup, at: usize) -> Option<usize> {
        (0..at).rev().find(|&i| !self.skips(lookup, i))
    }

    /// Goes through the word once with a lookup, for glyphs of `form` when there is one.
    fn run(&mut self, number: u16, form: Option<Form>) {
        let Some(lookup) = self.lookup(number) else {
            return;
        };
        let wanted = |g: &Glyph| form.is_none_or(|f| g.form == f);
        // Only this kind goes from the end to the start.
        if !self.positions && self.table(&lookup, 0).is_some_and(|(_, kind)| kind == 8) {
            for at in (0..self.glyphs.len()).rev() {
                if wanted(&self.glyphs[at]) && !self.skips(&lookup, at) {
                    self.apply(&lookup, at, 0);
                }
            }
            return;
        }
        let mut at = 0;
        while at < self.glyphs.len() {
            let next = if wanted(&self.glyphs[at]) && !self.skips(&lookup, at) {
                let left = self.glyphs.len() - at;
                self.apply(&lookup, at, 0)
                    // Always onward, also when glyphs went away.
                    .filter(|&next| next > at || self.glyphs.len() - at < left)
            } else {
                None
            };
            at = next.unwrap_or(at + 1);
        }
    }

    /// Applies the first subtable that knows the glyph and says where to go on.
    fn apply(&mut self, lookup: &Lookup, at: usize, depth: usize) -> Option<usize> {
        self.work = self.work.checked_sub(1)?;
        (0..at16(self.data, lookup.at + 4)?).find_map(|n| {
            let (table, kind) = self.table(lookup, n)?;
            match (self.positions, kind) {
                (false, 1) => self.single(table, at),
                (false, 2) => self.multiple(table, at),
                (false, 4) => self.ligature(lookup, table, at),
                (false, 8) => self.reverse(lookup, table, at),
                (false, 5) | (true, 7) => self.context(lookup, table, at, depth),
                (false, 6) | (true, 8) => self.chain(lookup, table, at, depth),
                (true, 1) => self.adjust(table, at),
                (true, 2) => self.pair(lookup, table, at),
                (true, 3) => self.cursive(lookup, table, at),
                (true, 4) => self.mark_on_base(table, at),
                (true, 5) => self.mark_on_ligature(table, at),
                (true, 6) => self.mark_on_mark(lookup, table, at),
                _ => None,
            }
        })
    }

    fn coverage(&self, table: usize, field: usize, glyph: u16) -> Option<usize> {
        let place = table + at16(self.data, table + field)?;
        covered(self.data, place, glyph)
    }

    fn single(&mut self, table: usize, at: usize) -> Option<usize> {
        let id = self.glyphs[at].id;
        let index = self.coverage(table, 2, id)?;
        self.glyphs[at].id = if u16_at(self.data, table)? == 1 {
            id.wrapping_add(u16_at(self.data, table + 4)?)
        } else if index < at16(self.data, table + 4)? {
            u16_at(self.data, table + 6 + index * 2)?
        } else {
            return None;
        };
        Some(at + 1)
    }

    fn multiple(&mut self, table: usize, at: usize) -> Option<usize> {
        let index = self.coverage(table, 2, self.glyphs[at].id)?;
        let list = table + at16(self.data, table + 6 + index * 2)?;
        let count = at16(self.data, list)?;
        if self.glyphs.len() + count > self.room {
            return None;
        }
        let ids: Option<Vec<u16>> = (0..count)
            .map(|n| u16_at(self.data, list + 2 + n * 2))
            .collect();
        let glyph = self.glyphs[at];
        let new = ids?.into_iter().map(|id| Glyph { id, ..glyph });
        self.glyphs.splice(at..=at, new);
        Some(at + count)
    }

    fn ligature(&mut self, lookup: &Lookup, table: usize, at: usize) -> Option<usize> {
        let data = self.data;
        let index = self.coverage(table, 2, self.glyphs[at].id)?;
        let set = table + at16(data, table + 6 + index * 2)?;
        for n in 0..at16(data, set)? {
            let ligature = set + at16(data, set + 2 + n * 2)?;
            let count = at16(data, ligature + 2)?;
            let rest: Pattern = (ligature + 4, count.checked_sub(1)?, By::Glyph);
            if let Some(places) = self.matches(lookup, at, rest, Self::next) {
                let id = u16_at(data, ligature)?;
                return Some(self.join(id, &places));
            }
        }
        None
    }

    /// Puts one glyph in the place of several. Marks between them remember their letter.
    fn join(&mut self, id: u16, places: &[usize]) -> usize {
        let first = places[0];
        let all_marks = places.iter().all(|&p| self.class(p) == MARK);
        let number = if all_marks {
            self.glyphs[first].ligature
        } else {
            self.ligatures += 1;
            self.ligatures
        };
        let mut letters = 0_u8;
        for (n, &place) in places.iter().enumerate() {
            let part = self.glyphs[place];
            let before = letters;
            letters = letters.saturating_add(part.letters.max(1));
            // Up to the next part, and behind the last one as long as they sat on it.
            let until = places.get(n + 1).copied().unwrap_or(self.glyphs.len());
            for i in place + 1..until {
                if self.class(i) != MARK {
                    break;
                }
                let mark = &mut self.glyphs[i];
                if all_marks || n + 1 == places.len() && part.ligature != mark.ligature {
                    break;
                }
                let own = match mark.letter {
                    0 => part.letters.max(1),
                    letter => letter.min(part.letters.max(1)),
                };
                mark.letter = before.saturating_add(own);
                mark.ligature = number;
            }
        }
        for &place in places {
            let part = self.glyphs[place];
            let whole = &mut self.glyphs[first];
            whole.first = whole.first.min(part.first);
            whole.last = whole.last.max(part.last);
            whole.mark &= part.mark;
        }
        let whole = &mut self.glyphs[first];
        whole.id = id;
        if !all_marks {
            whole.ligature = number;
            whole.letters = letters;
            whole.letter = 0;
        }
        for &place in places[1..].iter().rev() {
            self.glyphs.remove(place);
        }
        first + 1
    }

    fn reverse(&mut self, lookup: &Lookup, table: usize, at: usize) -> Option<usize> {
        let data = self.data;
        let index = self.coverage(table, 2, self.glyphs[at].id)?;
        let back = (table + 6, at16(data, table + 4)?, By::Coverage(table));
        let ahead = back.0 + back.1 * 2;
        let ahead = (ahead + 2, at16(data, ahead)?, By::Coverage(table));
        self.matches(lookup, at, back, Self::previous)?;
        self.matches(lookup, at, ahead, Self::next)?;
        let new = ahead.0 + ahead.1 * 2;
        if index < at16(data, new)? {
            self.glyphs[at].id = u16_at(data, new + 2 + index * 2)?;
        }
        Some(at)
    }

    /// Whether the glyph fits number `n` of a pattern.
    fn fits(&self, (at, _, by): Pattern, n: usize, glyph: u16) -> Option<bool> {
        let value = u16_at(self.data, at + n * 2)?;
        Some(match by {
            By::Glyph => value == glyph,
            By::Class(table) => class(self.data, table, glyph) == value,
            By::Coverage(from) => covered(self.data, from + usize::from(value), glyph).is_some(),
        })
    }

    /// `at` and the places of the glyphs that match the pattern beside it, in one direction.
    fn matches(
        &self,
        lookup: &Lookup,
        at: usize,
        pattern: Pattern,
        step: impl Fn(&Self, &Lookup, usize) -> Option<usize>,
    ) -> Option<Vec<usize>> {
        if pattern.1 > MAX_CONTEXT {
            return None;
        }
        let mut places = Vec::with_capacity(pattern.1 + 1);
        places.push(at);
        let mut place = at;
        for n in 0..pattern.1 {
            place = step(self, lookup, place)?;
            if !self.fits(pattern, n, self.glyphs[place].id)? {
                return None;
            }
            places.push(place);
        }
        Some(places)
    }

    fn context(&mut self, lookup: &Lookup, table: usize, at: usize, depth: usize) -> Option<usize> {
        let data = self.data;
        let id = self.glyphs[at].id;
        let none = (0, 0, By::Glyph);
        let (rules, by) = match u16_at(data, table)? {
            3 => {
                let count = at16(data, table + 2)?;
                let first = (table + 6, count, By::Coverage(table));
                if !self.fits(first, 0, id)? {
                    return None;
                }
                let rest = (table + 8, count.checked_sub(1)?, By::Coverage(table));
                let then = (table + 6 + count * 2, at16(data, table + 4)?);
                return self.follow(lookup, at, [none, rest, none], then, depth);
            }
            1 => (
                table + at16(data, table + 6 + self.coverage(table, 2, id)? * 2)?,
                By::Glyph,
            ),
            _ => {
                self.coverage(table, 2, id)?;
                let classes = table + at16(data, table + 4)?;
                let own = usize::from(class(data, classes, id));
                if own >= at16(data, table + 6)? {
                    return None;
                }
                let rules = after(table, at16(data, table + 8 + own * 2)?)?;
                (rules, By::Class(classes))
            }
        };
        (0..at16(data, rules)?).find_map(|n| {
            let rule = rules + at16(data, rules + 2 + n * 2)?;
            let count = at16(data, rule)?.checked_sub(1)?;
            let then = (rule + 4 + count * 2, at16(data, rule + 2)?);
            self.follow(lookup, at, [none, (rule + 4, count, by), none], then, depth)
        })
    }

    fn chain(&mut self, lookup: &Lookup, table: usize, at: usize, depth: usize) -> Option<usize> {
        let data = self.data;
        let id = self.glyphs[at].id;
        // Three lists behind each other, each with its length. The middle one may leave out the
        // glyph the rule begins with.
        let lists = |from: usize, by: [By; 3], first: usize| {
            let back = (from + 2, at16(data, from)?, by[0]);
            let from = back.0 + back.1 * 2;
            let input = (from + 2, at16(data, from)?.checked_sub(first)?, by[1]);
            let from = input.0 + input.1 * 2;
            let ahead = (from + 2, at16(data, from)?, by[2]);
            let from = ahead.0 + ahead.1 * 2;
            Some(([back, input, ahead], (from + 2, at16(data, from)?)))
        };
        let (rules, by) = match u16_at(data, table)? {
            3 => {
                let (mut parts, then) = lists(table + 2, [By::Coverage(table); 3], 0)?;
                if !self.fits(parts[1], 0, id)? {
                    return None;
                }
                parts[1].0 += 2;
                parts[1].1 = parts[1].1.checked_sub(1)?;
                return self.follow(lookup, at, parts, then, depth);
            }
            1 => (
                table + at16(data, table + 6 + self.coverage(table, 2, id)? * 2)?,
                [By::Glyph; 3],
            ),
            _ => {
                self.coverage(table, 2, id)?;
                let classes = |field| Some(table + at16(data, table + field)?);
                let [back, input, ahead] = [classes(4)?, classes(6)?, classes(8)?];
                let own = usize::from(class(data, input, id));
                if own >= at16(data, table + 10)? {
                    return None;
                }
                let rules = after(table, at16(data, table + 12 + own * 2)?)?;
                (rules, [back, input, ahead].map(By::Class))
            }
        };
        (0..at16(data, rules)?).find_map(|n| {
            let rule = rules + at16(data, rules + 2 + n * 2)?;
            let (parts, then) = lists(rule, by, 1)?;
            self.follow(lookup, at, parts, then, depth)
        })
    }

    /// Checks the glyphs before, from and after `at`, and starts the lookups of the rule.
    fn follow(
        &mut self,
        lookup: &Lookup,
        at: usize,
        [back, input, ahead]: [Pattern; 3],
        (records, count): (usize, usize),
        depth: usize,
    ) -> Option<usize> {
        let mut places = self.matches(lookup, at, input, Self::next)?;
        let last = places.last().copied().unwrap_or(at);
        self.matches(lookup, last, ahead, Self::next)?;
        self.matches(lookup, at, back, Self::previous)?;
        let mut end = last + 1;
        if depth >= MAX_DEPTH {
            return Some(end);
        }
        for n in 0..count {
            let record = records + n * 4;
            let index = at16(self.data, record)?;
            let Some(&place) = places.get(index) else {
                continue;
            };
            let Some(inner) = self.lookup(u16_at(self.data, record + 2)?) else {
                continue;
            };
            let before = self.glyphs.len();
            if place >= before || self.apply(&inner, place, depth + 1).is_none() {
                continue;
            }
            // The glyphs of the rule stand elsewhere when some were added or taken away.
            let now = self.glyphs.len();
            if now > before {
                let more = now - before;
                for p in &mut places[index + 1..] {
                    *p += more;
                }
                places.splice(index + 1..index + 1, (1..=more).map(|k| place + k));
                end += more;
            } else if now < before {
                let fewer = before - now;
                let gone = fewer.min(places.len() - index - 1);
                places.drain(index + 1..index + 1 + gone);
                for p in &mut places[index + 1..] {
                    *p = p.saturating_sub(fewer);
                }
                end = end.saturating_sub(fewer).max(place);
            }
        }
        Some(end)
    }

    /// A distance with what the design of a variable font adds to it.
    fn varied(&self, value: i16, device: Option<usize>) -> f32 {
        let more = || {
            let device = device?;
            if u16_at(self.data, device + 4)? != 0x8000 {
                return None;
            }
            let (outer, inner) = (at16(self.data, device)?, at16(self.data, device + 2)?);
            self.design?.delta(self.data, self.store?, outer, inner)
        };
        f32::from(value) + more().unwrap_or(0.)
    }

    /// Moves a glyph by the value at `at`, whose own distances count from `from`.
    fn place(&mut self, glyph: usize, format: u16, at: usize, from: usize) -> Option<()> {
        let mut read = at;
        let mut values = [0.; 4];
        let mut devices = at + (format & 15).count_ones() as usize * 2;
        for (n, value) in values.iter_mut().enumerate() {
            let own = if format >> (n + 4) & 1 != 0 {
                let device = after(from, at16(self.data, devices)?);
                devices += 2;
                device
            } else {
                None
            };
            if format >> n & 1 != 0 {
                *value = self.varied(i16_at(self.data, read)?, own);
                read += 2;
            }
        }
        let g = &mut self.glyphs[glyph];
        g.x += values[0];
        g.y += values[1];
        g.advance += values[2];
        Some(())
    }

    fn adjust(&mut self, table: usize, at: usize) -> Option<usize> {
        let index = self.coverage(table, 2, self.glyphs[at].id)?;
        let format = u16_at(self.data, table + 4)?;
        let value = if u16_at(self.data, table)? == 1 {
            table + 6
        } else {
            table + 8 + index * format.count_ones() as usize * 2
        };
        self.place(at, format, value, table)?;
        Some(at + 1)
    }

    fn pair(&mut self, lookup: &Lookup, table: usize, at: usize) -> Option<usize> {
        let data = self.data;
        let index = self.coverage(table, 2, self.glyphs[at].id)?;
        let next = self.next(lookup, at)?;
        let (left, right) = (self.glyphs[at].id, self.glyphs[next].id);
        let formats = [u16_at(data, table + 4)?, u16_at(data, table + 6)?];
        let sizes = formats.map(|f| f.count_ones() as usize * 2);
        let (value, from) = if u16_at(data, table)? == 1 {
            let set = table + at16(data, table + 10 + index * 2)?;
            let step = 2 + sizes[0] + sizes[1];
            let (mut low, mut high) = (0, at16(data, set)?);
            loop {
                if low >= high {
                    return None;
                }
                let middle = (low + high) / 2;
                let record = set + 2 + middle * step;
                match u16_at(data, record)?.cmp(&right) {
                    std::cmp::Ordering::Equal => break (record + 2, set),
                    std::cmp::Ordering::Less => low = middle + 1,
                    std::cmp::Ordering::Greater => high = middle,
                }
            }
        } else {
            let class = |field: usize, glyph| {
                let table = table + at16(data, table + field)?;
                Some(usize::from(class(data, table, glyph)))
            };
            let (a, b) = (class(8, left)?, class(10, right)?);
            let (rows, columns) = (at16(data, table + 12)?, at16(data, table + 14)?);
            if a >= rows || b >= columns {
                return None;
            }
            let value = table + 16 + (a * columns + b) * (sizes[0] + sizes[1]);
            (value, table)
        };
        self.place(at, formats[0], value, from)?;
        self.place(next, formats[1], value + sizes[0], from)?;
        Some(if formats[1] != 0 { next + 1 } else { next })
    }

    fn anchor(&self, at: usize) -> Option<(f32, f32)> {
        let data = self.data;
        let device = |field: usize| {
            (u16_at(data, at) == Some(3))
                .then(|| after(at, at16(data, at + field)?))
                .flatten()
        };
        Some((
            self.varied(i16_at(data, at + 2)?, device(6)),
            self.varied(i16_at(data, at + 4)?, device(8)),
        ))
    }

    fn cursive(&mut self, lookup: &Lookup, table: usize, at: usize) -> Option<usize> {
        let data = self.data;
        let anchor = |word: &Self, glyph: usize, field: usize| {
            let index = word.coverage(table, 2, word.glyphs[glyph].id)?;
            let place = at16(data, table + 6 + index * 4 + field)?;
            word.anchor(after(table, place)?)
        };
        let entry = anchor(self, at, 0)?;
        let before = self.previous(lookup, at)?;
        let exit = anchor(self, before, 2)?;
        if self.rtl {
            let reach = exit.0 + self.glyphs[before].x;
            self.glyphs[before].advance -= reach;
            self.glyphs[before].x -= reach;
            self.glyphs[at].advance = entry.0 + self.glyphs[at].x;
        } else {
            self.glyphs[before].advance = exit.0 + self.glyphs[before].x;
            let reach = entry.0 + self.glyphs[at].x;
            self.glyphs[at].advance -= reach;
            self.glyphs[at].x -= reach;
        }
        // One of the two stays on the line and the other follows its height.
        let (child, parent, rise) = if lookup.flags & 1 != 0 {
            (before, at, entry.1 - exit.1)
        } else {
            (at, before, exit.1 - entry.1)
        };
        // A chain that came from the other side turns around.
        let origin = parent;
        let mut link = (child, parent, rise);
        for _ in 0..self.glyphs.len() {
            let (child, parent, rise) = link;
            let old = self.glyphs[child].joint;
            let height = self.glyphs[child].y;
            self.glyphs[child].joint = Some(Joint::Stroke(parent));
            self.glyphs[child].y = rise;
            match old {
                Some(Joint::Stroke(p)) if p != origin => link = (p, child, -height),
                _ => break,
            }
        }
        if let Some(Joint::Stroke(p)) = self.glyphs[parent].joint {
            if p == child {
                self.glyphs[parent].joint = None;
                self.glyphs[parent].y = 0.;
            }
        }
        Some(at + 1)
    }

    /// Puts the mark at `at` on `anchor` of the glyph `base`.
    fn attach(
        &mut self,
        at: usize,
        base: usize,
        marks: usize,
        index: usize,
        anchors: impl Fn(usize) -> Option<usize>,
    ) -> Option<usize> {
        let record = marks + 2 + index * 4;
        let class = at16(self.data, record)?;
        let own = self.anchor(marks + at16(self.data, record + 2)?)?;
        let target = self.anchor(anchors(class)?)?;
        let mark = &mut self.glyphs[at];
        mark.x = target.0 - own.0;
        mark.y = target.1 - own.1;
        mark.joint = Some(Joint::Mark(base));
        Some(at + 1)
    }

    fn mark_on_base(&mut self, table: usize, at: usize) -> Option<usize> {
        let data = self.data;
        let index = self.coverage(table, 2, self.glyphs[at].id)?;
        let base = (0..at).rev().find(|&i| self.class(i) != MARK)?;
        let place = self.coverage(table, 4, self.glyphs[base].id)?;
        let classes = at16(data, table + 6)?;
        let marks = table + at16(data, table + 8)?;
        let bases = table + at16(data, table + 10)?;
        self.attach(at, base, marks, index, |class| {
            let field = bases + 2 + (place * classes + class) * 2;
            after(bases, at16(data, field)?)
        })
    }

    fn mark_on_ligature(&mut self, table: usize, at: usize) -> Option<usize> {
        let data = self.data;
        let index = self.coverage(table, 2, self.glyphs[at].id)?;
        let base = (0..at).rev().find(|&i| self.class(i) != MARK)?;
        let place = self.coverage(table, 4, self.glyphs[base].id)?;
        let classes = at16(data, table + 6)?;
        let marks = table + at16(data, table + 8)?;
        let list = table + at16(data, table + 10)?;
        let ligature = list + at16(data, list + 2 + place * 2)?;
        let letters = at16(data, ligature)?;
        let mark = self.glyphs[at];
        // The letter it was typed after, or the last one.
        let letter = if mark.ligature == self.glyphs[base].ligature && mark.letter > 0 {
            usize::from(mark.letter).min(letters)
        } else {
            letters
        };
        let row = letter.checked_sub(1)?;
        self.attach(at, base, marks, index, |class| {
            let field = ligature + 2 + (row * classes + class) * 2;
            after(ligature, at16(data, field)?)
        })
    }

    fn mark_on_mark(&mut self, lookup: &Lookup, table: usize, at: usize) -> Option<usize> {
        let data = self.data;
        let index = self.coverage(table, 2, self.glyphs[at].id)?;
        let base = self.previous(lookup, at)?;
        if self.class(base) != MARK {
            return None;
        }
        // Both on the same letter of the same glyph.
        let (a, b) = (self.glyphs[at], self.glyphs[base]);
        let together = if a.ligature == b.ligature {
            a.ligature == 0 || a.letter == b.letter
        } else {
            (a.ligature > 0 && a.letter == 0) || (b.ligature > 0 && b.letter == 0)
        };
        if !together {
            return None;
        }
        let place = self.coverage(table, 4, b.id)?;
        let classes = at16(data, table + 6)?;
        let marks = table + at16(data, table + 8)?;
        let bases = table + at16(data, table + 10)?;
        self.attach(at, base, marks, index, |class| {
            let field = bases + 2 + (place * classes + class) * 2;
            after(bases, at16(data, field)?)
        })
    }

    /// Takes the width from marks and turns the joints into distances from the pen.
    fn finish(&mut self, has_marks: bool, middle: impl Fn(u16) -> Option<f32>) {
        let marks: Vec<bool> = (0..self.glyphs.len())
            .map(|i| self.class(i) == MARK || !has_marks && self.glyphs[i].mark)
            .collect();
        for (glyph, &mark) in self.glyphs.iter_mut().zip(&marks) {
            if mark {
                glyph.advance = 0.;
            }
        }
        if !has_marks {
            // The font does not say where its marks go: over the middle of the letter.
            let mut width = 0.;
            for (glyph, mark) in self.glyphs.iter_mut().zip(marks) {
                if !mark {
                    width = glyph.advance;
                } else if let Some(middle) = middle(glyph.id) {
                    let pen = if self.rtl { 0. } else { width };
                    glyph.x = width * 0.5 - middle - pen;
                }
            }
        }
        let mut done = vec![false; self.glyphs.len()];
        let mut chain = Vec::new();
        for start in 0..self.glyphs.len() {
            let mut at = start;
            while !done[at] {
                done[at] = true;
                match self.glyphs[at].joint {
                    Some(Joint::Mark(to) | Joint::Stroke(to)) => {
                        chain.push(at);
                        at = to;
                    }
                    None => break,
                }
            }
            while let Some(at) = chain.pop() {
                match self.glyphs[at].joint {
                    Some(Joint::Stroke(to)) => self.glyphs[at].y += self.glyphs[to].y,
                    Some(Joint::Mark(to)) => {
                        // From the pen of the mark to the pen of what it sits on.
                        let between: f32 = if self.rtl {
                            self.glyphs[to + 1..=at].iter().map(|g| g.advance).sum()
                        } else {
                            -self.glyphs[to..at].iter().map(|g| g.advance).sum::<f32>()
                        };
                        let base = self.glyphs[to];
                        let mark = &mut self.glyphs[at];
                        mark.x += base.x + between;
                        mark.y += base.y;
                    }
                    None => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::arabic::form_at;

    /// A table with features for Arabic, each with one lookup of a kind.
    fn table(features: &[(&[u8; 4], u16, Vec<u16>)]) -> Vec<u8> {
        let count = features.len() as u16;
        let tag = |tag: &[u8; 4]| {
            let half = |n: usize| u16::from_be_bytes([tag[n], tag[n + 1]]);
            [half(0), half(2)]
        };
        let [a, b] = tag(b"arab");
        let mut scripts = vec![1, a, b, 8, 4, 0, 0, 0xFFFF, count];
        scripts.extend(0..count);
        let (mut names, mut lists) = (vec![count], Vec::new());
        let (mut lookups, mut bodies) = (vec![count], Vec::new());
        for (n, (name, kind, body)) in features.iter().enumerate() {
            names.extend(tag(name));
            names.push(2 + count * 6 + n as u16 * 6);
            lists.extend([0, 1, n as u16]);
            lookups.push(2 + count * 2 + bodies.len() as u16 * 2);
            bodies.extend([*kind, 0, 1, 8]);
            bodies.extend(body);
        }
        let names: Vec<u16> = names.into_iter().chain(lists).collect();
        let first = 10 + scripts.len() as u16 * 2;
        let head = [1, 0, 10, first, first + names.len() as u16 * 2];
        let all = head.into_iter().chain(scripts).chain(names);
        let all = all.chain(lookups).chain(bodies);
        all.flat_map(u16::to_be_bytes).collect()
    }
    /// Puts the glyph `to` in the place of `from`.
    fn single(from: u16, to: u16) -> Vec<u16> {
        vec![2, 8, 1, to, 1, 1, from]
    }
    fn letters(word: &str) -> Vec<Letter> {
        let letter = |(at, ch)| Letter {
            ch,
            part: at,
            through: at,
            form: form_at(word, at, ch),
        };
        word.char_indices().map(letter).collect()
    }
    /// Beh, hah, lam, alef and fatha of a small font.
    fn glyph(c: char) -> u16 {
        "\0بحلا\u{64E}".chars().position(|own| own == c).unwrap_or(0) as u16
    }
    fn set(word: &str, gsub: &[u8], gpos: &[u8]) -> Vec<Glyph> {
        let data = [gsub, gpos].concat();
        let tables = Tables {
            data: &data,
            gsub: (!gsub.is_empty()).then_some(0),
            gpos: (!gpos.is_empty()).then_some(gsub.len()),
            gdef: None,
            design: None,
        };
        let plan = tables.plan(Script::Arabic);
        tables.shape(&plan, &letters(word), true, glyph, |_| 100., |_| Some(50.))
    }
    fn ids(glyphs: &[Glyph]) -> Vec<u16> {
        glyphs.iter().map(|g| g.id).collect()
    }
    fn joined() -> Vec<u8> {
        table(&[
            (b"init", 1, single(1, 11)),
            (b"init", 1, single(3, 13)),
            (b"medi", 1, single(3, 23)),
            (b"fina", 1, single(2, 12)),
            (b"fina", 1, single(4, 14)),
            // Lam and alef are one glyph.
            (b"rlig", 4, vec![1, 18, 1, 8, 1, 4, 30, 2, 14, 1, 1, 13]),
        ])
    }

    #[test]
    fn letters_take_the_form_of_their_place_in_the_word() {
        assert_eq!(ids(&set("بح", &joined(), &[])), [11, 12]);
        assert_eq!(ids(&set("ب ح", &joined(), &[])), [1, 0, 2]);
        // Alef never joins what follows it, so the beh behind it stands alone.
        assert_eq!(ids(&set("بلاب", &joined(), &[])), [11, 23, 14, 1]);
        let word = set("لا", &joined(), &[]);
        assert_eq!(ids(&word), [30]);
        assert_eq!((word[0].first, word[0].last), (0, 2));
    }

    #[test]
    fn a_mark_sits_where_the_font_puts_it_and_takes_no_room() {
        let mark = vec![
            1, 12, 18, 1, 24, 36, 1, 1, 5, 1, 1, 12, 1, 0, 6, 1, 10, 0, 1, 4, 1, 60, 700,
        ];
        let gpos = table(&[(b"mark", 4, mark)]);
        let word = set("بح\u{64E}", &joined(), &gpos);
        assert_eq!(ids(&word), [11, 12, 5]);
        assert_eq!((word[2].x, word[2].y, word[2].advance), (50., 700., 0.));
        // Without such a table it goes over the middle of its letter.
        let word = set("بح\u{64E}", &joined(), &[]);
        assert_eq!((word[2].x, word[2].advance), (0., 0.));
    }

    #[test]
    fn a_damaged_font_or_one_that_goes_in_circles_ends() {
        let whole = joined();
        for end in 0..whole.len() {
            set("بلا\u{64E}ح", &whole[..end], &whole[..end]);
            let mut bent = whole.clone();
            bent[end] ^= 0xFF;
            set("بلا\u{64E}ح", &bent, &bent);
        }
        // A rule that starts itself for every letter it fits.
        let circle = vec![1, 8, 1, 14, 1, 1, 1, 1, 4, 1, 1, 0, 0];
        set(&"ب".repeat(200), &table(&[(b"calt", 5, circle)]), &[]);
    }
}
