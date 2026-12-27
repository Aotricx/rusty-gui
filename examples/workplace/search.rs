//! Search from any page, and the notifications that still need attention.
//!
//! Open Search on Home or press Cmd/Ctrl+K. An empty query shows recent
//! chats, commands and places. Move with the arrows, then press Enter.
//! In Notifications, open a row or choose one of its actions. On narrow
//! screens the actions share a menu. F8 moves to the latest toast for Undo.
use super::{data::*, home::preview, icon, parts::*};
use rusty_gui::prelude::*;
use std::{cell::RefCell, rc::Rc};

/// One group of notifications. The list grows with its rows inside the page scroller.
struct Group {
    list: Shared<ActionList>,
    targets: Vec<(String, Target)>,
}

impl Group {
    fn choice(&self) -> Option<(Target, String)> {
        let mut list = self.list.borrow_mut();
        if let Some((key, action)) = list.take_row_action() {
            let (_, target) = self.targets.iter().find(|(k, _)| *k == key)?;
            return Some((target.clone(), action));
        }
        if list.was_activated() {
            let (_, target) = self.targets.get(list.selected_index()?)?;
            return Some((target.clone(), "open".into()));
        }
        None
    }
}

/// Count conversations once, even if several messages arrived.
pub fn unread(data: &Data) -> u32 {
    let chats = data
        .chats
        .iter()
        .filter(|c| !c.muted && c.unread > 0)
        .count();
    (chats + data.unread_in("inbox") + data.questions()) as u32
}

pub struct Notifications {
    desk: Desk,
    content: Slot,
    read: Shared<Button>,
    groups: Vec<Group>,
    layers: Rc<RefCell<LayerStack>>,
}

impl Notifications {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let content = slot(Space::fixed(0., 0.));
        let view = Scrollable::new(page(content.clone(), 760.));
        let screen = Self {
            desk,
            content,
            read: shared(Button::new("Mark all as read").with_variant(ButtonVariant::Secondary)),
            groups: vec![],
            layers: Rc::new(RefCell::new(LayerStack::new())),
        };
        (screen, view)
    }

    fn group(
        &mut self,
        page: Column,
        title: &str,
        rows: impl IntoIterator<Item = (ListRowItem, Target, Vec<ListAction>)>,
    ) -> Column {
        let mut list = List::new(vec![])
            .with_label(title)
            .with_variant(ListVariant::Plain)
            .with_actions()
            .with_layers(self.layers.clone());
        let mut targets = vec![];
        let mut items = vec![];
        for (item, target, actions) in rows {
            list.set_row_actions(&item.id, actions);
            targets.push((item.id.clone(), target));
            items.push(item);
        }
        if items.is_empty() {
            return page;
        }
        list.set_items(items);
        let group = Group {
            list: shared(list),
            targets,
        };
        let section = Column::new()
            .with_gap(space().s2)
            .push(SectionTitle::new(title))
            .push_sized(group.list.clone(), rest());
        self.groups.push(group);
        page.push_sized(section, rest())
    }

    fn act(&self, target: Target, action: &str) {
        let mut data = self.desk.store.borrow_mut();
        match (target, action) {
            (target, "open") => self.desk.go(target),
            (Target::Mail(id), "archive") => {
                let undo = data.move_mail(&[id], "archive");
                self.desk.say("Mail archived", undo);
            }
            (Target::Chat(id, _), "mute") => {
                let Some(chat) = data.chat_mut(id) else {
                    return;
                };
                let was = chat.muted;
                chat.muted = !was;
                let undo = data.undoable(move |data| {
                    if let Some(chat) = data.chat_mut(id) {
                        chat.muted = was;
                    }
                });
                self.desk
                    .say(if was { "Chat unmuted" } else { "Chat muted" }, Some(undo));
            }
            (target, "read") => self.mark_read(&mut data, Some(target)),
            _ => self
                .desk
                .trouble("This notification is no longer available."),
        }
    }

    fn mark_read(&self, data: &mut Data, only: Option<Target>) {
        let mut chats = vec![];
        let mut mail = vec![];
        for chat in &mut data.chats {
            if chat.unread > 0
                && only
                    .as_ref()
                    .is_none_or(|t| matches!(t, Target::Chat(id, _) if *id == chat.id))
            {
                chats.push((chat.id, std::mem::take(&mut chat.unread)));
            }
        }
        for m in &mut data.mails {
            if m.unread
                && m.folder == "inbox"
                && only.as_ref().is_none_or(|t| *t == Target::Mail(m.id))
            {
                mail.push(m.id);
                m.unread = false;
            }
        }
        if chats.is_empty() && mail.is_empty() {
            return;
        }
        let undo = data.undoable(move |data| {
            for (id, count) in chats {
                if let Some(chat) = data.chat_mut(id) {
                    chat.unread = (chat.unread + count).min(chat.said.len());
                }
            }
            data.mark_mail(&mail, true);
        });
        self.desk.say("Marked as read", Some(undo));
    }
}

impl Screen for Notifications {
    fn react(&mut self, _root: &mut Root, _event: &Event) {
        if self.read.borrow_mut().was_clicked() {
            self.mark_read(&mut self.desk.store.borrow_mut(), None);
        }
        if let Some((target, action)) = self.groups.iter().find_map(Group::choice) {
            self.act(target, &action);
        }
    }

    fn refresh(&mut self) {
        let store = self.desk.store.clone();
        let data = store.borrow();
        self.groups.clear();
        let s = space();
        let mut page = Column::new().with_gap(s.s5);
        let title = PageHeader::new("Notifications");
        let chats = data.chats_in_order();
        let mut mail: Vec<_> = data
            .mails
            .iter()
            .filter(|m| m.unread && m.folder == "inbox")
            .collect();
        mail.sort_by_key(|m| std::cmp::Reverse(m.at));
        if !mail.is_empty() || chats.iter().any(|c| c.unread > 0) {
            page = page.push_sized(
                Row::new()
                    .with_gap(s.s2)
                    .push_sized(title, rest())
                    .push(self.read.clone()),
                rest(),
            );
        } else {
            page = page.push(title).push_sized(
                EmptyState::new("All caught up", "No unread mail or messages."),
                rest(),
            );
        }
        if !data.online {
            page = page.push_sized(
                Notice::new("Offline", "Showing notifications saved on this device."),
                rest(),
            );
        }
        let read = || ListAction::new("read", "Mark as read", IconName::Check);
        let previews = data.settings.previews;
        let messages = |muted| {
            chats
                .iter()
                .filter(move |c| c.muted == muted && (muted || c.unread > 0))
                .map(|chat| {
                    let mut row = ListRowItem::new(chat.id, &chat.title)
                        .with_meta(chat.last().map_or_else(String::new, |m| m.at.short()));
                    if previews {
                        row = row.with_description(preview(&data, chat));
                    }
                    let mut actions = vec![];
                    if chat.unread > 0 {
                        row = row.with_badge(chat.unread.to_string());
                        actions.push(read());
                    }
                    actions.push(if chat.muted {
                        ListAction::new("mute", "Unmute chat", IconName::Bell)
                    } else {
                        ListAction::new("mute", "Mute chat", IconName::BellOff)
                    });
                    (row, Target::Chat(chat.id, None), actions)
                })
        };
        page = self.group(page, "Messages", messages(false));
        page = self.group(
            page,
            "Mail",
            mail.into_iter().map(|m| {
                let row = if previews {
                    ListRowItem::new(m.id.to_string(), &m.subject).with_description(&m.from.0)
                } else {
                    ListRowItem::new(m.id.to_string(), &m.from.0)
                }
                .with_meta(m.at.short());
                (
                    row,
                    Target::Mail(m.id),
                    vec![
                        read(),
                        ListAction::new("archive", "Archive", IconName::Archive),
                    ],
                )
            }),
        );
        let questions = data.threads.iter().filter_map(|thread| {
            let title = thread.turns.iter().find_map(|turn| match turn {
                Turn::Ask {
                    title,
                    verdict: Verdict::Waiting,
                    ..
                } => Some(title),
                _ => None,
            })?;
            let row = if previews {
                ListRowItem::new(thread.id.to_string(), title).with_description(&thread.title)
            } else {
                ListRowItem::new(thread.id.to_string(), "Review requested")
            }
            .with_meta(thread.at.short());
            Some((row, Target::Thread(thread.id), vec![]))
        });
        page = self.group(page, "Review in Assistant", questions);
        page = self.group(page, "Muted chats", messages(true));
        for connection in &data.connections {
            if connection.state == super::data::Link::Connecting {
                page = page.push_sized(
                    Notice::new(connection.name, "Checking for updates…"),
                    rest(),
                );
            } else if let Some(problem) = connection.problem {
                page = page.push_sized(
                    Notice::new(connection.name, problem).with_tone(Tone::Warning),
                    rest(),
                );
            }
        }
        put(&self.content, page);
    }
}

/// The dialog lives over the current page. Escape returns to the same spot,
/// including an unfinished draft.
pub struct Search {
    field: Shared<SearchField>,
    list: Shared<SuggestionList>,
    body: Slot,
    targets: Vec<Target>,
    seen: u64,
}

impl Search {
    pub fn open(root: &mut Root, desk: &Desk, query: &str) -> Self {
        let field = shared(
            SearchField::new()
                .with_results(true)
                .with_label("Search everywhere")
                .with_placeholder("Search or run a command")
                .with_value(query),
        );
        let mut search = Self {
            field,
            list: shared(SuggestionList::new(vec![]).with_wrap(true)),
            body: slot(Space::fixed(0., 0.)),
            targets: vec![],
            seen: 0,
        };
        let data = desk.store.borrow();
        search.results(&data, true);
        let content = Column::new()
            .with_gap(space().s2)
            .push_sized(search.field.clone(), rest())
            .push_sized(search.body.clone(), Sizing::fill());
        let title = if data.online {
            "Search"
        } else {
            "Search · Offline"
        };
        let dialog = Dialog::new(title)
            .with_size(DialogSize::Lg)
            .with_body_height(space().s8 * 18.)
            .with_content(content, Some(search.field.borrow().id()));
        root.show("search", dialog);
        search
    }

    fn results(&mut self, data: &Data, edited: bool) {
        self.seen = data.revision;
        let field = self.field.borrow();
        let query = field.value().trim();
        let mut hits = data.search(query);
        if query.is_empty() {
            hits.sort_by_key(|hit| match hit.target {
                Target::Command(_) => 1,
                Target::Place(_) => 2,
                _ => 0,
            });
        }
        let mut groups = vec![];
        let active = self
            .list
            .borrow()
            .active_key()
            .and_then(|key| self.targets.get(key.parse::<usize>().ok()?).cloned());
        self.targets.clear();
        for group in hits.chunk_by(|a, b| a.group == b.group) {
            let mut rows = vec![];
            for hit in group {
                let symbol = match hit.target {
                    Target::Chat(..) => IconName::Chat,
                    Target::Mail(_) => IconName::Mail,
                    Target::Note(_) => IconName::Note,
                    Target::File(_) => IconName::File,
                    Target::Event(_) | Target::Occurrence(..) => IconName::Calendar,
                    Target::Person(_) => IconName::Person,
                    Target::Thread(_) => IconName::Sparkles,
                    Target::Place(id) | Target::Page(id, _) => icon(id),
                    Target::Command("compose") => IconName::Edit,
                    Target::Command("event") => IconName::Calendar,
                    Target::Command("note") => IconName::Note,
                    Target::Command("theme") => IconName::Palette,
                    Target::Command("chat") => IconName::Chat,
                    Target::Command(_) => IconName::Laptop,
                };
                let title = match hit.target {
                    Target::Command("offline") if !data.online => "Go online",
                    Target::Command("theme") if query.is_empty() => "Switch theme",
                    _ => &hit.title,
                };
                let mut row =
                    Suggestion::new(self.targets.len().to_string(), title).with_icon(symbol);
                // Dates can occupy half the line on a phone. Give the event title
                // a whole line and keep the time together with the location.
                if matches!(hit.target, Target::Event(_)) {
                    row = row.with_detail(if hit.detail.is_empty() {
                        hit.meta.clone()
                    } else {
                        format!("{} · {}", hit.meta, hit.detail)
                    });
                } else {
                    if !hit.detail.is_empty() {
                        let detail = match hit.target {
                            Target::Chat(_, Some(_)) | Target::Note(_) | Target::Thread(_) => {
                                parse_markdown(&hit.detail).plain_text(hit.detail.len())
                            }
                            _ => hit.detail.clone(),
                        };
                        row = row.with_detail(detail);
                    }
                    if !hit.meta.is_empty() {
                        row = row.with_status(&hit.meta);
                    }
                }
                self.targets.push(hit.target.clone());
                rows.push(row);
            }
            groups.push(SuggestionGroup::new(group[0].group, rows));
        }
        let mut list = self.list.borrow_mut();
        list.set_groups(groups);
        list.set_query(query);
        if self.targets.is_empty() {
            put(
                &self.body,
                EmptyState::new("No results", "Try fewer words or check the spelling."),
            );
        } else {
            let selected = if edited {
                None
            } else {
                active.and_then(|target| self.targets.iter().position(|t| *t == target))
            };
            list.set_active_key(&selected.unwrap_or(0).to_string());
            put(&self.body, self.list.clone());
        }
    }
}

pub fn react(search: &mut Option<Search>, root: &mut Root, desk: &Desk) {
    let Some(open) = search else { return };
    if root.take_answer("search").is_some() || !root.is_dialog_open() {
        *search = None;
        return;
    }
    if let Some(key) = open.field.borrow_mut().take_key() {
        open.list.borrow_mut().handle_key(key);
    }
    let choice = open.list.borrow_mut().take_choice();
    if let Some(key) = choice {
        let target = key.parse::<usize>().ok().and_then(|i| open.targets.get(i));
        if let Some(target) = target {
            root.close_dialog();
            desk.go(target.clone());
            *search = None;
            return;
        }
    }
    let edited = open.field.borrow_mut().take_changed();
    if edited || open.seen != desk.store.borrow().revision {
        open.results(&desk.store.borrow(), edited);
        root.repaint();
    }
}
