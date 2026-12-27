//! Each language keeps its own additions to the sample dictionary.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;
use std::{
    cell::RefCell,
    collections::BTreeMap,
    ops::Range,
    rc::{Rc, Weak},
};

const LANGUAGES: [&str; 3] = ["English", "French", "Spanish"];
// A browser or headless host has no system dictionary. Each example
// teaches the checker just one mistake and its correction.
const LESSONS: [(&str, &str, &str); LANGUAGES.len()] = [
    ("Please recieve the parcel.", "recieve", "receive"),
    ("Un petit bonjor.", "bonjor", "bonjour"),
    ("Muchas gracais.", "gracais", "gracias"),
];

pub(super) struct ExampleChecker {
    typo: &'static str,
    correction: &'static str,
    accepted: bool,
    store: Weak<RefCell<Data>>,
}
impl rusty_gui::spelling::Checker for ExampleChecker {
    fn misspelled(&mut self, text: &str) -> Vec<Range<usize>> {
        if self.accepted {
            return Vec::new();
        }
        text.match_indices(self.typo)
            .map(|(at, word)| at..at + word.len())
            .filter(|r| {
                !text[..r.start].ends_with(char::is_alphabetic)
                    && !text[r.end..].starts_with(char::is_alphabetic)
            })
            .collect()
    }
    fn suggestions(&mut self, text: &str, word: Range<usize>) -> Vec<String> {
        if text.get(word) == Some(self.typo) && !self.accepted {
            vec![self.correction.to_owned()]
        } else {
            Vec::new()
        }
    }
    fn learn(&mut self, word: &str) {
        if word == self.typo {
            self.accepted = true;
            if let Some(store) = self.store.upgrade() {
                let _ = store.borrow_mut().add_word(word);
            }
        }
    }
    fn ignore(&mut self, word: &str) {
        if word == self.typo {
            self.accepted = true;
            if let Some(store) = self.store.upgrade() {
                let mut data = store.borrow_mut();
                let language = data.spelling.language;
                data.spelling.ignored[language] = true;
                data.changed();
            }
        }
    }
}

struct Preview {
    body: Slot,
    sentences: [Shared<TextBox>; LANGUAGES.len()],
    showing: Option<(usize, bool)>,
}

impl Preview {
    fn new() -> Self {
        Self {
            body: slot(Space::fill()),
            sentences: LESSONS.map(|(sentence, _, _)| {
                shared(
                    TextBox::new()
                        .with_label("Try spelling")
                        .with_kind(TextKind::Prose)
                        .with_value(sentence),
                )
            }),
            showing: None,
        }
    }

    fn refresh(&mut self, dictionary: &Dictionary, store: &Store) {
        let index = dictionary.language;
        let checker = dictionary.checker(store);
        let key = (index, checker.accepted);
        if self.showing == Some(key) {
            return;
        }
        self.showing = Some(key);
        let hint = format!(
            "Edit the sentence to try spelling. This sample only checks “{}”.",
            checker.typo
        );
        put(
            &self.body,
            Column::new()
                .with_gap(space().s2)
                .push_sized(self.sentences[index].clone(), rest())
                .push(Text::new(hint).tone(Tone::Neutral)),
        );
        rusty_gui::spelling::use_checker(checker);
    }
}

#[derive(Default)]
pub struct Dictionary {
    language: usize,
    ignored: [bool; LANGUAGES.len()],
    words: [BTreeMap<String, String>; LANGUAGES.len()],
}
impl Dictionary {
    pub(super) fn checker(&self, store: &Store) -> ExampleChecker {
        let (_, typo, correction) = LESSONS[self.language];
        ExampleChecker {
            typo,
            correction,
            store: Rc::downgrade(store),
            accepted: self.ignored[self.language] || self.words[self.language].contains_key(typo),
        }
    }
}
pub fn sample() -> Dictionary {
    let mut dictionary = Dictionary::default();
    for (list, word) in dictionary
        .words
        .iter_mut()
        .zip(["Eastquay", "Bellemer", "Puertoazul"])
    {
        list.insert(word.to_lowercase(), word.into());
    }
    dictionary
}
impl Data {
    fn spelling_preferences(&mut self, language: usize, enabled: bool) {
        if self.settings.spelling != enabled {
            rusty_gui::spelling::set_enabled(enabled);
            self.settings.spelling = enabled;
        }
        self.spelling.language = language;
        self.changed();
    }
    fn add_word(&mut self, word: &str) -> Result<(), &'static str> {
        if word.is_empty() || word.chars().any(char::is_whitespace) {
            return Err("Enter one word at a time.");
        }
        let words = &mut self.spelling.words[self.spelling.language];
        let key = word.to_lowercase();
        if words.contains_key(&key) {
            return Err("That word is already in this dictionary.");
        }
        words.insert(key, word.into());
        self.changed();
        Ok(())
    }
    fn forget_word(&mut self, key: &str) -> Option<u64> {
        let language = self.spelling.language;
        let word = self.spelling.words[language].remove(key)?;
        Some(self.undoable(move |data| {
            data.spelling.words[language]
                .entry(word.to_lowercase())
                .or_insert(word);
        }))
    }
}
pub struct Spelling {
    desk: Desk,
    columns: Shared<PageColumns>,
    preview: Option<Preview>,
    enabled: Shared<Switch>,
    language: Shared<PickList>,
    input: Shared<TextBox>,
    add: Shared<Button>,
    list: Slot,
    remove: Vec<(String, Shared<IconButton>)>,
}
impl Spelling {
    pub fn new(desk: Desk, preview: bool) -> (Self, impl Widget + 'static) {
        let s = space();
        let enabled = shared(Switch::new("Check spelling").with_trailing());
        let language = shared(PickList::new(LANGUAGES).with_label("Language"));
        let input = shared(
            TextBox::new()
                .with_label("New dictionary word")
                .with_placeholder("New word"),
        );
        let add = main_button("Add");
        let list = slot(Space::fill());
        let preview = preview.then(Preview::new);
        let mut body = Column::new()
            .with_gap(s.s4)
            .push_sized(enabled.clone(), rest())
            .push_sized(FormRow::new("Language", language.clone()), rest());
        if let Some(sample) = &preview {
            body = body.push_sized(sample.body.clone(), rest());
        }
        let body = body
            .push_sized(Rule::horizontal(), rest())
            .push(SectionTitle::new("Personal dictionary"))
            .push(
                Text::new("Keep names and specialist terms for this language.").tone(Tone::Neutral),
            )
            .push_sized(
                Row::new()
                    .with_gap(s.s2)
                    .with_align(Alignment::Center)
                    .push_sized(input.clone(), rest())
                    .push(add.clone()),
                rest(),
            )
            .push_sized(list.clone(), rest());
        let columns = beyond(PageColumn::new(
            "Spelling",
            Scrollable::new(page(body, 620.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                preview,
                enabled,
                language,
                input,
                add,
                list,
                remove: vec![],
            },
            columns,
        )
    }
}
impl Screen for Spelling {
    fn deep(&self) -> bool {
        true
    }
    fn react(&mut self, _: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        let mut data = self.desk.store.borrow_mut();
        let user_language = self.language.borrow_mut().take_changed();
        let enabled = self.enabled.borrow().is_checked();
        if user_language.is_some() || enabled != data.settings.spelling {
            let language = user_language.unwrap_or(data.spelling.language);
            data.spelling_preferences(language, enabled);
        }
        let mut input = self.input.borrow_mut();
        if input.was_submitted() || self.add.borrow_mut().was_clicked() {
            match data.add_word(input.value().trim()) {
                Ok(()) => input.set_value(""),
                Err(reason) => self.desk.trouble(reason),
            }
        }
        for (key, button) in &self.remove {
            if button.borrow_mut().was_clicked() {
                self.desk.say("Word removed", data.forget_word(key));
                break;
            }
        }
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        if let Some(sample) = &mut self.preview {
            sample.refresh(&data.spelling, &self.desk.store);
        }
        let index = data.spelling.language;
        self.enabled
            .borrow_mut()
            .set_checked(data.settings.spelling);
        if !self.language.borrow().is_open() {
            self.language.borrow_mut().set_selected(index);
        }
        self.remove.clear();
        let s = space();
        let mut list = Column::new().with_gap(s.s2);
        for (key, word) in &data.spelling.words[index] {
            let remove = shared(IconButton::new(IconName::Close, format!("Remove {word}")));
            let row = Row::new()
                .with_gap(s.s2)
                .with_align(Alignment::Center)
                .push_sized(Text::new(word), rest())
                .push(remove.clone());
            list = list.push_sized(row, rest());
            self.remove.push((key.clone(), remove));
        }
        if self.remove.is_empty() {
            list = list.push(Text::new("No personal words yet.").tone(Tone::Neutral));
        }
        put(&self.list, list);
    }
}
