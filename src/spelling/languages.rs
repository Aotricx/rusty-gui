//! Several dictionaries at once, for systems whose dictionaries know single words. A word is right
//! when one of the person's languages has it. A sentence that is in none of them is checked with the
//! installed dictionary that knows it best.
use super::{Checker, words::words};
use std::{collections::HashMap, ops::Range};

/// The words of one language.
pub(crate) trait Dictionary {
    fn knows(&mut self, word: &str) -> bool;
    fn suggest(&mut self, word: &str) -> Vec<String>;
    fn learn(&mut self, word: &str);
    fn ignore(&mut self, word: &str);
}

struct Loaded {
    tag: String,
    words: Box<dyn Dictionary>,
    known: HashMap<String, bool>,
}

impl Loaded {
    fn knows(&mut self, word: &str) -> bool {
        if let Some(known) = self.known.get(word) {
            return *known;
        }
        if self.known.len() > 20_000 {
            self.known.clear();
        }
        // Dictionaries write the apostrophe of a typewriter.
        let known = self.words.knows(word)
            || word.contains('’') && self.words.knows(&word.replace('’', "'"));
        self.known.insert(word.to_owned(), known);
        known
    }
}

type Open = Box<dyn FnMut(&str) -> Option<Box<dyn Dictionary>>>;

/// The dictionaries of the person's languages, and the other ones by name.
pub(crate) struct Languages {
    own: Vec<Loaded>,
    /// `None` until a sentence needs it.
    others: Vec<(String, Option<Loaded>)>,
    open: Open,
}

/// The words of a sentence that tell its language. Fewer are a name or an exclamation.
const TELLING: usize = 4;

fn language(tag: &str) -> String {
    let end = tag.find(['-', '_', '.', '@']).unwrap_or(tag.len());
    tag[..end].to_ascii_lowercase()
}
fn same(a: &str, b: &str) -> bool {
    a.replace('-', "_")
        .eq_ignore_ascii_case(&b.replace('-', "_"))
}

#[derive(Clone, Copy, PartialEq)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
    Hebrew,
    Arabic,
    Other,
}
fn script_of(word: &str) -> Script {
    match word.chars().find(|c| c.is_alphabetic()).unwrap_or(' ') as u32 {
        0..=0x24f | 0x1e00..=0x1eff => Script::Latin,
        0x370..=0x3ff | 0x1f00..=0x1fff => Script::Greek,
        0x400..=0x52f => Script::Cyrillic,
        0x590..=0x5ff => Script::Hebrew,
        0x600..=0x6ff | 0x750..=0x77f => Script::Arabic,
        _ => Script::Other,
    }
}
fn script_for(tag: &str) -> Script {
    match language(tag).as_str() {
        "ru" | "uk" | "be" | "bg" | "mk" | "kk" | "mn" => Script::Cyrillic,
        "sr" if !tag.to_ascii_lowercase().contains("latn") => Script::Cyrillic,
        "el" => Script::Greek,
        "he" | "yi" => Script::Hebrew,
        "ar" | "fa" | "ur" => Script::Arabic,
        "hi" | "bn" | "gu" | "kn" | "ml" | "mr" | "ne" | "pa" | "ta" | "te" | "si" | "th"
        | "ko" | "hy" | "ka" | "km" | "lo" => Script::Other,
        _ => Script::Latin,
    }
}

impl Languages {
    /// `wanted` are the languages of the person, the first one first, and `installed` the names of
    /// the dictionaries. `None` when there is no dictionary at all.
    pub fn new(wanted: &[String], installed: &[String], mut open: Open) -> Option<Self> {
        let mut own: Vec<Loaded> = Vec::new();
        for tag in wanted {
            // The region of the person, else any other of the same language.
            let exact = installed.iter().find(|have| same(have, tag));
            let near = || installed.iter().find(|h| language(h) == language(tag));
            let Some(name) = exact.or_else(near) else {
                continue;
            };
            if own.iter().any(|o| o.tag == *name) {
                continue;
            }
            own.extend(load(&mut open, name));
        }
        let mut others: Vec<(String, Option<Loaded>)> = Vec::new();
        for name in installed {
            let known = |tag: &str| language(tag) == language(name);
            if !own.iter().any(|o| known(&o.tag)) && !others.iter().any(|(tag, _)| known(tag)) {
                others.push((name.clone(), None));
            }
        }
        (!own.is_empty() || !others.is_empty()).then_some(Self { own, others, open })
    }

    /// The other language that `words` are in: it has half of them or more, and more than the
    /// person's own have.
    fn other(&mut self, words: &[&str]) -> Option<&mut Loaded> {
        if words.len() < TELLING {
            return None;
        }
        let own = &mut self.own;
        let known = words.iter().filter(|w| own.iter_mut().any(|o| o.knows(w)));
        let mut best = (known.count().max((words.len() - 1) / 2), None);
        let script = script_of(words[0]);
        for (at, (tag, words_of)) in self.others.iter_mut().enumerate() {
            if script_for(tag) != script {
                continue;
            }
            if words_of.is_none() {
                *words_of = load(&mut self.open, tag);
            }
            let Some(loaded) = words_of else { continue };
            let count = words.iter().filter(|w| loaded.knows(w)).count();
            if count > best.0 {
                best = (count, Some(at));
            }
        }
        self.others.get_mut(best.1?)?.1.as_mut()
    }

    fn everyone(&mut self) -> impl Iterator<Item = &mut Loaded> {
        let others = self.others.iter_mut().filter_map(|(_, o)| o.as_mut());
        self.own.iter_mut().chain(others)
    }
}

fn load(open: &mut Open, tag: &str) -> Option<Loaded> {
    Some(Loaded {
        tag: tag.to_owned(),
        words: open(tag)?,
        known: HashMap::new(),
    })
}

/// The sentences of `text`.
fn sentences(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut start = 0;
    for (at, sign) in text.match_indices(['.', '!', '?', '\n', ';', ':']) {
        let end = at + sign.len();
        if text[end..].starts_with(char::is_whitespace) || end == text.len() {
            found.push(start..end);
            start = end;
        }
    }
    found.push(start..text.len());
    found
}

impl Checker for Languages {
    fn misspelled(&mut self, text: &str) -> Vec<Range<usize>> {
        let mut wrong = Vec::new();
        for sentence in sentences(text) {
            let found = words(&text[sentence.clone()]);
            let found: Vec<_> = found
                .into_iter()
                .map(|w| sentence.start + w.start..sentence.start + w.end)
                .collect();
            let telling: Vec<&str> = found.iter().map(|w| &text[w.clone()]).collect();
            let mut unknown: Vec<bool> = telling
                .iter()
                .map(|word| {
                    let script = script_of(word);
                    let mut reads = false;
                    let known = self.own.iter_mut().any(|own| {
                        let own_script = script_for(&own.tag) == script;
                        reads |= own_script;
                        own_script && own.knows(word)
                    });
                    reads && !known
                })
                .collect();
            if let Some(other) = self.other(&telling) {
                let script = script_for(&other.tag);
                for (unknown, word) in unknown.iter_mut().zip(&telling) {
                    if *unknown || script_of(word) == script {
                        *unknown = script_of(word) == script && !other.knows(word);
                    }
                }
                // A word of the person's own language in it is still right.
                for (unknown, word) in unknown.iter_mut().zip(&telling) {
                    *unknown = *unknown && !self.own.iter_mut().any(|own| own.knows(word));
                }
            }
            let pairs = found.into_iter().zip(unknown);
            wrong.extend(pairs.filter(|(_, unknown)| *unknown).map(|(word, _)| word));
        }
        wrong
    }

    fn suggestions(&mut self, text: &str, word: Range<usize>) -> Vec<String> {
        let Some(wrong) = text.get(word.clone()) else {
            return Vec::new();
        };
        let sentence = sentences(text).into_iter().find(|s| s.end >= word.end);
        let around = &text[sentence.unwrap_or(0..text.len())];
        let telling: Vec<&str> = words(around).into_iter().map(|w| &around[w]).collect();
        if let Some(other) = self.other(&telling) {
            return other.words.suggest(wrong);
        }
        // The language with most of the words around it is asked first.
        let mut lists: Vec<(usize, Vec<String>)> = Vec::new();
        for own in &mut self.own {
            let known = telling.iter().filter(|w| own.knows(w)).count();
            lists.push((known, own.words.suggest(wrong)));
        }
        lists.sort_by_key(|(known, _)| std::cmp::Reverse(*known));
        let mut all = Vec::new();
        for word in lists.into_iter().flat_map(|(_, list)| list) {
            if !all.contains(&word) {
                all.push(word);
            }
        }
        all
    }

    fn learn(&mut self, word: &str) {
        if let Some(first) = self.everyone().next() {
            first.words.learn(word);
        }
        self.everyone().for_each(|l| {
            l.known.insert(word.to_owned(), true);
        });
        self.ignore(word);
    }

    fn ignore(&mut self, word: &str) {
        for loaded in self.everyone() {
            loaded.words.ignore(word);
            loaded.known.remove(word);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Words(Vec<String>);
    impl Dictionary for Words {
        fn knows(&mut self, word: &str) -> bool {
            self.0.contains(&word.to_lowercase())
        }
        fn suggest(&mut self, word: &str) -> Vec<String> {
            let first = word.chars().next();
            let like = self.0.iter().filter(|w| w.chars().next() == first);
            like.cloned().collect()
        }
        fn learn(&mut self, word: &str) {
            self.0.push(word.to_lowercase());
        }
        fn ignore(&mut self, word: &str) {
            self.learn(word);
        }
    }

    fn languages(wanted: &[&str]) -> Languages {
        let names = ["de_DE", "en_US", "fr_FR", "ru_RU"].map(String::from);
        let open = |tag: &str| {
            let words = match tag {
                "de_DE" => "wir sehen uns morgen im büro das ist gut",
                "en_US" => "we meet tomorrow in the office don't that is good",
                "fr_FR" => "nous sommes demain au bureau avec tout le monde",
                _ => "до завтра в офисе",
            };
            let words = words.split(' ').map(String::from).collect();
            Some(Box::new(Words(words)) as Box<dyn Dictionary>)
        };
        let wanted: Vec<_> = wanted.iter().map(|w| w.to_string()).collect();
        Languages::new(&wanted, &names, Box::new(open)).expect("has dictionaries")
    }
    fn wrong<'a>(checker: &mut Languages, text: &'a str) -> Vec<&'a str> {
        let found = checker.misspelled(text);
        found.into_iter().map(|w| &text[w]).collect()
    }

    #[test]
    fn a_word_is_right_in_every_language_of_the_person() {
        let mut both = languages(&["en-US", "de"]);
        let text = "We meet tomorrw, don’t we? Wir sehen uns morgn im Büro. Office, gut";
        assert_eq!(wrong(&mut both, text), ["tomorrw", "morgn"]);
    }

    #[test]
    fn a_sentence_in_another_installed_language_is_checked_in_that_one() {
        let mut english = languages(&["en_GB"]);
        let text = "That is good. Nous sommes demain au buro avec tout le monde. Bonjour!";
        assert_eq!(wrong(&mut english, text), ["buro", "Bonjour"]);
        let buro = text.find("buro").unwrap_or_default();
        assert_eq!(english.suggestions(text, buro..buro + 4), ["bureau"]);
        // Also with a mistake in every second word.
        let mut german = languages(&["de_DE"]);
        let text = "We meat tomorrow inn the offis";
        assert_eq!(wrong(&mut german, text), ["meat", "inn", "offis"]);
        // Letters that no dictionary of the person has are not theirs to judge.
        assert!(wrong(&mut english, "Привет 会議 good").is_empty());
        assert_eq!(wrong(&mut english, "до завтра в офисе привет"), ["привет"]);
    }

    #[test]
    fn a_learned_word_is_right_in_every_language() {
        let mut both = languages(&["en", "de"]);
        assert_eq!(wrong(&mut both, "Symbiote"), ["Symbiote"]);
        both.learn("Symbiote");
        assert!(wrong(&mut both, "Symbiote").is_empty());
        assert!(languages(&["pl"]).own.is_empty());
    }
}
