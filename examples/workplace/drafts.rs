//! An interrupted save left two drafts. Review the complete messages before choosing.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

#[derive(Clone, Copy)]
enum Keep {
    Local,
    Remote,
    Both,
}

pub fn sample(data: &mut Data) {
    data.other_draft = data.mail(11).cloned().map(|mut copy| {
        copy.from = ("Press office".into(), PRESS.into());
        copy.body =
            "The opening is free. Please credit the workshop when you print the photo.".into();
        copy.files.push(Attached::new("Ship model.png", 2_310_000));
        copy.at = at(0, 9, 16);
        copy
    });
}

impl Data {
    fn drafts(&self) -> Option<(&Mail, &Mail)> {
        let remote = self.other_draft.as_ref()?;
        Some((
            self.mail(remote.id).filter(|m| m.folder == "drafts")?,
            remote,
        ))
    }

    fn resolve_draft(&mut self, choice: Keep) -> Option<u64> {
        let id = self.drafts()?.0.id;
        let mut remote = self.other_draft.take()?;
        match choice {
            Keep::Remote => *self.mail_mut(id)? = remote,
            Keep::Both => {
                remote.id = self.id();
                remote.thread = remote.id;
                self.mails.push(remote);
            }
            Keep::Local => {}
        }
        self.changed();
        Some(id)
    }
}

pub struct Drafts {
    desk: Desk,
    columns: Shared<PageColumns>,
    keep: Shared<Button>,
    local: Shared<Button>,
    remote: Shared<Button>,
    content: Slot,
    pending: Option<Keep>,
}

fn copy(label: &str, mail: &Mail, action: Shared<Button>) -> impl Widget + 'static {
    let s = space();
    let mut words = Column::new()
        .with_gap(s.s2)
        .push(SectionTitle::new(label))
        .push(Text::new(format!("{}  ·  {}", mail.from.1, mail.at.clock())).tone(Tone::Neutral))
        .push(Text::new(format!("To {}", mail.to.join(", "))));
    if !mail.cc.is_empty() {
        words = words.push(Text::new(format!("Copy to {}", mail.cc.join(", "))));
    }
    words = words
        .push(Text::new(&mail.subject).weight(FontWeight::SemiBold))
        .push(Text::new(&mail.body));
    for file in &mail.files {
        words = words.push(
            Row::new()
                .with_gap(s.s2)
                .push(Icon::new(IconName::Attachment))
                .push_sized(
                    Text::new(format!("{} · {}", file.name, size(file.bytes))),
                    rest(),
                ),
        );
    }
    Container::new(words.push_sized(action, rest()))
        .with_surface()
        .with_fill()
        .with_padding(Insets::all(s.s4))
}

impl Drafts {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let content = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "Review drafts",
            Scrollable::new(page(content.clone(), 920.)),
        ));
        let this = Self {
            desk,
            columns: columns.clone(),
            content,
            keep: main_button("Keep both"),
            local: shared(Button::new("Use this device")),
            remote: shared(Button::new("Use server copy")),
            pending: None,
        };
        (this, columns)
    }
    fn resolve(&self, choice: Keep) {
        if let Some(id) = self.desk.store.borrow_mut().resolve_draft(choice) {
            self.desk.go(Target::Mail(id));
        }
    }
}

impl Screen for Drafts {
    fn deep(&self) -> bool {
        true
    }
    fn refresh(&mut self) {
        let s = space();
        let data = self.desk.store.borrow();
        let Some((local, remote)) = data.drafts() else {
            return put(&self.content, Text::new("No competing edits to review."));
        };
        let copies = Grid::fitting(360.)
            .with_gap(s.s4)
            .push(copy("This device", local, self.local.clone()))
            .push(copy("Mail server", remote, self.remote.clone()));
        let actions = Row::new()
            .with_gap(s.s3)
            .with_align(Alignment::Center)
            .push(self.keep.clone())
            .push_sized(
                Text::new("Save two separate drafts.").tone(Tone::Neutral),
                rest(),
            );
        put(
            &self.content,
            Column::new()
                .with_gap(s.s4)
                .push(Text::new(
                    "This message changed on another device while you were offline.",
                ))
                .push_sized(copies, rest())
                .push_sized(actions, rest()),
        );
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if let Some(answer) = root.take_answer("choose-draft") {
            if let Some(choice) = self
                .pending
                .take()
                .filter(|_| answer == DialogResult::Confirmed)
            {
                self.resolve(choice);
            }
        }
        if went_back(&self.columns, &self.desk) {
            return;
        }
        if self.keep.borrow_mut().was_clicked() {
            self.resolve(Keep::Both);
        }
        for (button, choice, lost) in [
            (&self.local, Keep::Local, "the mail server"),
            (&self.remote, Keep::Remote, "this device"),
        ] {
            if button.borrow_mut().was_clicked() {
                self.pending = Some(choice);
                self.desk.ask(
                    "choose-draft",
                    Dialog::new("Discard the other draft?")
                        .with_body(format!(
                            "The copy on {lost}, including its attachments, will be discarded."
                        ))
                        .with_actions("Cancel", "Continue"),
                );
            }
        }
    }
}
