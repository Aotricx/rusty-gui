//! Notices of the system for what happens while the window is behind others.
//!
//! The rules are those of a real app: nothing during quiet hours or a meeting, nothing from muted
//! chats, no words of a message when previews are off, and a notice goes away once its message
//! was read. In this example they reach a desktop in memory, see [`Notifier::fake`].
use super::{calendar::Reminders, data::*, home::preview, parts::*};
use rusty_gui::{
    platform::{
        events::channel_sink,
        notify::{FakeNotifications, Notification, NotificationEvent, Notifier, Urgency},
    },
    prelude::*,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::mpsc::Receiver,
};

impl Data {
    /// Whether something new may appear on the desktop now.
    fn may_disturb(&self) -> bool {
        let settings = &self.settings;
        let (from, to) = (i64::from(settings.quiet_from), i64::from(settings.quiet_to));
        let minute = now().0.rem_euclid(24 * 60);
        // Quiet hours may go over midnight.
        let quiet = if from <= to {
            (from..to).contains(&minute)
        } else {
            minute >= from || minute < to
        };
        settings.desktop_alerts
            && !quiet
            && self.me().presence != Presence::Busy
            && !(self.in_front && settings.quiet_while_open)
    }
}

pub struct Notices {
    desk: Desk,
    out: Notifier,
    answers: Receiver<NotificationEvent>,
    /// The last message of each chat and all mails that were there before.
    chats: BTreeMap<&'static str, u64>,
    mails: BTreeSet<u64>,
    /// What stands on the desktop, and where a click leads.
    up: BTreeMap<String, Target>,
    /// Reminders that were told once.
    told: BTreeSet<String>,
}
impl Notices {
    pub fn new(desk: Desk) -> (Self, FakeNotifications) {
        let (sink, answers) = channel_sink();
        let (out, desktop) = Notifier::fake("Workplace", sink);
        let mut notices = Self {
            desk,
            out,
            answers,
            chats: BTreeMap::new(),
            mails: BTreeSet::new(),
            up: BTreeMap::new(),
            told: BTreeSet::new(),
        };
        notices.news();
        (notices, desktop)
    }

    /// Everything that came since the last call, whether it may be shown or not.
    fn news(&mut self) -> Vec<(String, Target, Notification)> {
        let store = self.desk.store.clone();
        let data = store.borrow();
        let mut news = vec![];
        let words = |text: String, hidden: &str| {
            if data.settings.previews {
                text
            } else {
                hidden.to_owned()
            }
        };
        for chat in &data.chats {
            let Some(last) = chat.last() else { continue };
            let known = self.chats.insert(chat.id, last.id);
            if known == Some(last.id) || last.from == ME || chat.muted || chat.unread == 0 {
                continue;
            }
            let body = words(preview(&data, chat), "New message");
            let token = format!("chat/{}", chat.id);
            // A later message replaces the notice of the one before.
            let notice = Notification::new(&chat.title, &body).with_tag(&token);
            news.push((token, Target::Chat(chat.id, None), notice));
        }
        for mail in &data.mails {
            let new = self.mails.insert(mail.id);
            if !new || !mail.unread || mail.folder != "inbox" || !data.settings.mail_alerts {
                continue;
            }
            let body = words(mail.subject.clone(), "New mail");
            let notice = Notification::new(&mail.from.0, &body);
            news.push((format!("mail/{}", mail.id), Target::Mail(mail.id), notice));
        }
        news
    }

    /// Whether the window is in front, and where a click on a notice leads.
    pub fn react(&mut self, event: &Event) {
        if matches!(event, Event::FocusGained | Event::FocusLost) {
            let mut data = self.desk.store.borrow_mut();
            let front = matches!(event, Event::FocusGained);
            if data.in_front != front {
                data.in_front = front;
                data.changed();
            }
        }
        while let Ok(answer) = self.answers.try_recv() {
            let token = match &answer {
                NotificationEvent::Activated { token, .. }
                | NotificationEvent::Closed { token, .. } => token,
            };
            let target = self.up.remove(token);
            if let (NotificationEvent::Activated { .. }, Some(target)) = (&answer, target) {
                self.desk.go(target);
            }
        }
    }

    pub fn post(&mut self, reminders: &Reminders) {
        let mut news = self.news();
        let data = self.desk.store.borrow();
        for event in reminders.shown() {
            let token = format!("event/{}/{}", event.id, event.from.0);
            if self.told.insert(token.clone()) {
                let body = format!("{}  ·  {}", event.hours(), event.place);
                let notice = Notification::new(&event.title, body.trim_end_matches([' ', '·']))
                    .with_urgency(Urgency::Critical);
                let target = Target::Occurrence(event.id, event.from.day());
                news.push((token, target, notice));
            }
        }
        if data.may_disturb() {
            for (token, target, notice) in news {
                let notice = notice.with_token(&token).with_sound(data.settings.sounds);
                // Without a desktop that shows it, the list of notifications still has it.
                if self.out.notify(&notice).is_ok() {
                    self.up.insert(token, target);
                }
            }
        }
        // What was read or answered here needs no notice any more.
        let done = |target: &Target| match target {
            Target::Chat(id, _) => data.chat(id).is_none_or(|c| c.unread == 0),
            Target::Mail(id) => data.mail(*id).is_none_or(|m| !m.unread),
            Target::Occurrence(id, day) => {
                let mut open = reminders.shown();
                !open.any(|e| e.id == *id && e.from.day() == *day)
            }
            _ => false,
        };
        self.up.retain(|token, target| {
            let done = done(target);
            if done {
                let _ = self.out.withdraw(token);
            }
            !done
        });
    }
}
