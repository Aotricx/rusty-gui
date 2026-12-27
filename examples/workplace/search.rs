//! Search from any page, and the notifications that still need attention.
//!
//! Open Search on Home or press Cmd/Ctrl+K. An empty query shows recent
//! chats, commands and places. Move with the arrows, then press Enter.
//! In Notifications, open a row or choose one of its actions. On narrow
//! screens the actions share a menu. F8 moves to the latest toast for Undo.
use super::{data::*, home::preview, parts::*};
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
        let messages = |muted| {
            chats
                .iter()
                .filter(move |c| c.muted == muted && (muted || c.unread > 0))
                .map(|chat| {
                    let mut row = ListRowItem::new(chat.id, &chat.title)
                        .with_description(preview(&data, chat))
                        .with_meta(chat.last().map_or_else(String::new, |m| m.at.short()));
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
                let row = ListRowItem::new(m.id.to_string(), &m.subject)
                    .with_description(&m.from.0)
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
            let row = ListRowItem::new(thread.id.to_string(), title)
                .with_description(&thread.title)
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
