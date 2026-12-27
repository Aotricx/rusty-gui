//! Progress and a single undo for a move of several messages.
use super::*;

/// The frame drives the job even after the person leaves Mail.
pub struct Jobs {
    current: Option<MailJob>,
    view: Slot,
}
impl Jobs {
    pub(super) fn new(view: Slot) -> Self {
        Self {
            current: None,
            view,
        }
    }
    pub(super) fn start(&mut self, data: &Data, ids: &[u64], to: &'static str, name: &str) -> bool {
        if self.current.is_some() {
            return false;
        }
        let job = MailJob::new(data, ids, to, name);
        put(&self.view, padded(job.row.clone(), space().s3, space().s2));
        self.current = Some(job);
        true
    }
    pub fn advance(&mut self, desk: &Desk, root: &mut Root, event: &Event) {
        if self
            .current
            .as_mut()
            .is_some_and(|job| job.advance(desk, root, event))
        {
            self.current = None;
            put(&self.view, Space::fixed(0., 0.));
        }
    }
}

struct MailJob {
    row: Shared<OperationRow>,
    to: &'static str,
    // A message may have moved since the operation started.
    work: Vec<(u64, &'static str, String)>,
    moved: Vec<(u64, &'static str)>,
    failed: Vec<String>,
    elapsed: f32,
    cursor: usize,
    finished: bool,
}

impl MailJob {
    fn new(data: &Data, ids: &[u64], to: &'static str, name: &str) -> Self {
        let mut work = vec![];
        for &id in ids {
            if let Some(mail) = data.mail(id) {
                if !work.iter().any(|(key, _, _)| *key == id) {
                    work.push((id, mail.folder, mail.subject.clone()));
                }
            }
        }
        let label = if to == "trash" {
            "Deleting mail".into()
        } else {
            format!("Moving to {name}")
        };
        let mut row = OperationRow::new("mail", label);
        row.set_state(OperationState::Working);
        row.set_actions([("stop", "Stop")]);
        row.set_progress(0, Some(work.len() as u64));
        Self {
            row: shared(row),
            to,
            work,
            moved: vec![],
            failed: vec![],
            elapsed: 0.,
            cursor: 0,
            finished: false,
        }
    }
    fn advance(&mut self, desk: &Desk, root: &mut Root, event: &Event) -> bool {
        let mut row = self.row.borrow_mut();
        let command = row.take_action().map(|(_, key)| key);
        if self.finished {
            if command.as_deref() == Some("failures") {
                let mut details = Column::new().with_gap(space().s3);
                for reason in &self.failed {
                    details = details.push_sized(Text::new(reason), rest());
                }
                desk.ask(
                    "mail-failures",
                    Dialog::new("Mail left in place").with_fitted_content(details, None),
                );
                row.set_pending(false);
                return false;
            }
            return command.is_some();
        }
        let stopped = command.as_deref() == Some("stop");
        if let Event::Tick { dt_ms } = event {
            self.elapsed += dt_ms;
        }
        if !stopped && self.elapsed < 500. {
            root.request_tick();
            return false;
        }
        let mut data = desk.store.borrow_mut();
        while !stopped && self.elapsed >= 500. && self.cursor < self.work.len() {
            self.elapsed -= 500.;
            let (id, from, subject) = &self.work[self.cursor];
            self.cursor += 1;
            let reason = if !data.online {
                "Offline"
            } else if !data.folders.iter().any(|f| f.id == self.to) {
                "Folder removed"
            } else if let Some(mail) = data
                .mails
                .iter_mut()
                .find(|m| m.id == *id && m.folder == *from)
            {
                if mail.folder != self.to {
                    self.moved.push((*id, *from));
                    mail.folder = self.to;
                    data.changed();
                }
                continue;
            } else {
                "Already moved or removed"
            };
            self.failed.push(format!("{subject} · {reason}"));
        }
        row.set_progress(self.cursor as u64, Some(self.work.len() as u64));
        root.repaint();
        if !stopped && self.cursor < self.work.len() {
            root.request_tick();
            return false;
        }
        self.finished = true;
        let count = self.moved.len();
        let moved = std::mem::take(&mut self.moved);
        let to = self.to;
        let undo = (count > 0).then(|| {
            data.undoable(move |data| {
                for (id, from) in moved {
                    if !data.folders.iter().any(|folder| folder.id == from) {
                        continue;
                    }
                    if let Some(mail) = data.mails.iter_mut().find(|m| m.id == id && m.folder == to)
                    {
                        mail.folder = from;
                    }
                }
            })
        });
        let status = if stopped {
            format!("Stopped · {count} moved")
        } else {
            format!("{count} moved")
        };
        desk.say(&status, undo);
        if self.failed.is_empty() {
            return true;
        }
        row.set_pending(false);
        row.set_state(if count == 0 {
            OperationState::Failed
        } else {
            OperationState::Partial
        });
        row.set_detail(format!("{} failed", self.failed.len()));
        row.set_actions([("failures", "Failures"), ("close", "Dismiss")]);
        false
    }
}
