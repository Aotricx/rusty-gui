//! Finds a message of one chat by its words, by who wrote it and by what it carries.
use super::{data::*, links, parts::*};
use rusty_gui::prelude::*;

const KINDS: [&str; 3] = ["All", "Links", "Files"];
/// More than this nobody reads. The next word makes the list shorter.
const MOST: usize = 50;

pub struct Find {
    chat: &'static str,
    field: Shared<SearchField>,
    who: Shared<PickList>,
    people: Vec<usize>,
    kind: Shared<SegmentedControl>,
    list: Shared<SuggestionList>,
    body: Slot,
    seen: Option<(String, Option<usize>, String, u64)>,
}
impl Find {
    pub fn open(root: &mut Root, desk: &Desk, id: &'static str) -> Option<Self> {
        let data = desk.store.borrow();
        let chat = data.chat(id)?;
        let mut people: Vec<_> = chat.said.iter().map(|s| s.from).collect();
        people.sort_unstable();
        people.dedup();
        let names = people.iter().map(|&p| match p {
            ME => "You",
            p => data.person(p).name,
        });
        let who = PickList::new(["Everybody"].into_iter().chain(names)).with_label("Written by");
        let kind = SegmentedControl::new(KINDS.map(|k| SegmentOption::new(k, k)).into())
            .with_selected(KINDS[0]);
        let mut find = Self {
            chat: id,
            field: shared(
                SearchField::new()
                    .with_results(true)
                    .with_label("Search in this chat")
                    .with_placeholder("Words of a message"),
            ),
            who: shared(who),
            people,
            kind: shared(kind),
            list: shared(SuggestionList::new(vec![]).with_wrap(true)),
            body: slot(Space::fixed(0., 0.)),
            seen: None,
        };
        find.who.borrow_mut().set_selected(0);
        find.results(&data);
        let s = space();
        let filters = Grid::fitting(200.)
            .with_gap(s.s2)
            .push(find.who.clone())
            .push(find.kind.clone());
        let content = Column::new()
            .with_gap(s.s2)
            .push_sized(find.field.clone(), rest())
            .push_sized(filters, rest())
            .push_sized(find.body.clone(), Sizing::fill());
        let dialog = Dialog::new(format!("Search in {}", chat.title))
            .with_body_height(s.s8 * 16.)
            .with_content(content, Some(find.field.borrow().id()));
        root.show("find", dialog);
        Some(find)
    }
    fn results(&mut self, data: &Data) {
        let query = self.field.borrow().value().trim().to_owned();
        let from = self.who.borrow().selected().unwrap_or(0);
        let from = from.checked_sub(1).map(|i| self.people[i]);
        let kind = self.kind.borrow().selected().unwrap_or(KINDS[0]).to_owned();
        let now = (query, from, kind, data.revision);
        if self.seen.as_ref() == Some(&now) {
            return;
        }
        let Some(chat) = data.chat(self.chat) else {
            return;
        };
        let words = now.0.to_lowercase();
        let words: Vec<_> = words.split_whitespace().collect();
        let found = chat.said.iter().rev().filter_map(|said| {
            if from.is_some_and(|p| p != said.from) {
                return None;
            }
            let files = said.files.iter().map(|f| f.name.as_str());
            let files = files.collect::<Vec<_>>().join(", ");
            let fits = match now.2.as_str() {
                "Links" => links::preview(data, &said.text).is_some(),
                "Files" => !files.is_empty(),
                _ => true,
            };
            let mut text = parse_markdown(&said.text).plain_text(400);
            if !files.is_empty() {
                text = format!("{text} {files}");
            }
            let low = text.to_lowercase();
            (fits && words.iter().all(|w| low.contains(w))).then(|| {
                let name = data.person(said.from).name;
                Suggestion::new(said.id.to_string(), name)
                    .with_avatar(Avatar::new(name))
                    .with_detail(text.trim())
                    .with_status(said.at.short())
            })
        });
        let found: Vec<_> = found.take(MOST).collect();
        if found.is_empty() {
            let nothing = EmptyState::new("No messages", "Try fewer words or another filter.");
            put(&self.body, nothing);
        } else {
            let first = found[0].key().to_owned();
            let mut list = self.list.borrow_mut();
            list.set_rows(found);
            list.set_query(&now.0);
            list.set_active_key(&first);
            put(&self.body, self.list.clone());
        }
        self.seen = Some(now);
    }
    /// The message to go to, once it is chosen.
    pub fn react(find: &mut Option<Self>, root: &mut Root, desk: &Desk) -> Option<u64> {
        let open = find.as_mut()?;
        if root.take_answer("find").is_some() || !root.is_dialog_open() {
            *find = None;
            return None;
        }
        if let Some(key) = open.field.borrow_mut().take_key() {
            open.list.borrow_mut().handle_key(key);
        }
        let choice = open.list.borrow_mut().take_choice();
        if let Some(message) = choice.and_then(|key| key.parse().ok()) {
            root.close_dialog();
            *find = None;
            return Some(message);
        }
        open.results(&desk.store.borrow());
        None
    }
}
