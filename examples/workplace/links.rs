//! Conversation links use local content only. No request is made to a pasted address.
use super::{data::*, parts::*};
use rusty_gui::{
    markdown::{self, Block, Inline},
    prelude::*,
    untrusted::display_host,
};
use std::collections::HashSet;

fn addresses(source: &str) -> Vec<String> {
    fn spans(items: &[Inline], out: &mut Vec<String>) {
        for item in items {
            match item {
                Inline::Link { url, .. } if display_host(url).is_some() => out.push(url.clone()),
                Inline::Bold(s) | Inline::Italic(s) | Inline::Strike(s) => spans(s, out),
                _ => {}
            }
        }
    }
    fn visit(blocks: &[Block], out: &mut Vec<String>) {
        for block in blocks {
            match block {
                Block::Heading { content, .. } | Block::Paragraph(content) => spans(content, out),
                Block::Quote(sub) => visit(sub, out),
                Block::List { items, .. } => {
                    for item in items {
                        visit(&item.blocks, out)
                    }
                }
                Block::Table { headers, rows, .. } => {
                    for cell in headers.iter().chain(rows.iter().flatten()) {
                        spans(cell, out)
                    }
                }
                Block::Code { .. } | Block::Rule => {}
            }
        }
    }
    let mut out = vec![];
    if source.contains("://") {
        visit(&markdown::parse(source).blocks, &mut out);
    }
    out
}

enum Destination {
    Open(Target),
    Guest(u64),
}
fn destination(data: &Data, url: &str) -> Option<Destination> {
    let path = url.strip_prefix("https://example.com/")?;
    if path.starts_with("share/") {
        return data.linked_item(url).map(Destination::Guest);
    }
    if let Some(number) = path.strip_prefix("files/") {
        return data
            .file(number.parse().ok()?)
            .map(|f| Destination::Open(Target::File(f.id)));
    }
    let id = if path == "texts" {
        302
    } else {
        path.strip_prefix("notes/")?.parse().ok()?
    };
    data.note(id).map(|n| Destination::Open(Target::Note(n.id)))
}

fn card(data: &Data, url: &str) -> Card {
    let host = display_host(url).unwrap_or_default();
    let base = Card::new().with_footer_text(host).with_subtitle_lines(3);
    match destination(data, url) {
        Some(Destination::Open(Target::Note(id))) => {
            if let Some(note) = data.note(id) {
                let body = note
                    .source
                    .strip_prefix("# ")
                    .and_then(|s| s.split_once('\n'))
                    .map_or(note.source.as_str(), |(_, s)| s);
                return base
                    .with_icon(IconName::Note)
                    .with_title(&note.title)
                    .with_subtitle(markdown::parse(body).plain_text(130));
            }
        }
        Some(Destination::Open(Target::File(id))) => {
            if let Some(file) = data.file(id) {
                let (icon, info) = match file.what {
                    Stored::Picture(_) => (IconName::Picture, size(file.bytes)),
                    Stored::Folder => (IconName::Folder, "Folder".into()),
                    _ => (IconName::File, size(file.bytes)),
                };
                return base
                    .with_icon(icon)
                    .with_title(&file.name)
                    .with_subtitle(format!("{info} · {}", data.person(file.by).name));
            }
        }
        Some(Destination::Guest(id)) => {
            let name = data
                .note(id)
                .map(|n| &n.title)
                .or_else(|| data.file(id).map(|f| &f.name));
            if let Some(name) = name {
                return base
                    .with_icon(IconName::Eye)
                    .with_title(name)
                    .with_subtitle("Guest view · Read only");
            }
        }
        _ => {}
    }
    if url.starts_with("https://example.com/") {
        base.with_icon(IconName::Lock)
            .with_title("Link unavailable")
            .with_subtitle("This item may have moved or access has ended.")
    } else {
        Card::new()
            .with_icon(IconName::Link)
            .with_title(host)
            .with_subtitle("External link · No local preview")
    }
}

/// A non-interactive preview for a message. The links page handles navigation.
pub fn preview(data: &Data, text: &str) -> Option<Card> {
    if destination(data, text).is_some() {
        return Some(card(data, text));
    }
    addresses(text).first().map(|url| card(data, url))
}

pub struct Links {
    desk: Desk,
    columns: Shared<PageColumns>,
    body: Slot,
    index: Option<usize>,
    actions: Vec<(Shared<Card>, Destination)>,
}
impl Links {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "Links",
            Scrollable::new(page(body.clone(), 760.)),
        ));
        let this = Self {
            desk,
            columns: columns.clone(),
            body,
            index: None,
            actions: vec![],
        };
        (this, columns)
    }
}
impl Screen for Links {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, target: &Target) {
        if let Target::Page(_, index) = target {
            self.index = Some(*index as usize);
            self.refresh();
        }
    }
    fn refresh(&mut self) {
        let Some(index) = self.index else { return };
        let data = self.desk.store.borrow();
        let Some(chat) = data.chats.get(index) else {
            return;
        };
        self.actions.clear();
        let mut tile = |card: Card, to: Option<Destination>| {
            let view = shared(card.with_action(to.is_some()));
            if let Some(to) = to {
                self.actions.push((view.clone(), to));
            }
            view
        };
        let mut seen = HashSet::new();
        let mut related = vec![];
        let mut body = Column::new()
            .with_gap(space().s3)
            .push(SectionTitle::new(&chat.title));
        for message in chat.said.iter().rev() {
            for url in addresses(&message.text) {
                if !seen.insert(url.clone()) {
                    continue;
                }
                let to = destination(&data, &url);
                if let Some(Destination::Open(Target::Note(id))) = &to {
                    if let Some(note) = data.note(*id) {
                        related.extend(addresses(&note.source));
                    }
                }
                let Some(view) = preview(&data, &url) else {
                    continue;
                };
                body = body
                    .push(
                        Text::new(format!(
                            "{} · {}",
                            data.person(message.from).name,
                            message.at.short()
                        ))
                        .tone(Tone::Neutral),
                    )
                    .push_sized(tile(view, to), rest());
            }
        }
        if seen.is_empty() {
            body = body.push(Text::new("No links in this conversation yet."));
        }
        let mut first = true;
        for url in related {
            if !seen.insert(url.clone()) {
                continue;
            }
            if first {
                body = body.push(SectionTitle::new("In linked notes"));
                first = false;
            }
            let to = destination(&data, &url);
            if let Some(view) = preview(&data, &url) {
                body = body.push_sized(tile(view, to), rest());
            }
        }
        put(&self.body, body);
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        root.take_answer("read-link");
        if went_back(&self.columns, &self.desk) {
            self.index = None;
            return;
        }
        for (tile, to) in &self.actions {
            if tile.borrow_mut().was_clicked() {
                match to {
                    Destination::Open(target) => self.desk.go(target.clone()),
                    Destination::Guest(id) => self.desk.ask(
                        "read-link",
                        Dialog::new("Guest view")
                            .with_body_height(456.)
                            .with_content(
                                super::sharing::guest_content(&self.desk.store.borrow(), *id),
                                None,
                            ),
                    ),
                }
                return;
            }
        }
    }
}
