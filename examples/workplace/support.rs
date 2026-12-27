//! Requests stay in the example. A picture in a sent message survives a change to Files.
use super::{data::*, parts::*, pictures::picture};
use rusty_gui::prelude::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

#[derive(Clone)]
struct Photo {
    name: String,
    scene: usize,
}
struct Post {
    author: usize,
    when: At,
    text: String,
    photos: Vec<Photo>,
}
struct Request {
    id: u64,
    subject: String,
    closed: bool,
    posts: Vec<Post>,
}
impl Request {
    fn status(&self) -> &'static str {
        if self.closed {
            "Resolved"
        } else if self.posts.last().is_some_and(|p| p.author != ME) {
            "Answered"
        } else {
            "Open"
        }
    }
}

#[derive(Default)]
pub struct Requests {
    items: Vec<Request>,
}

pub fn sample() -> Requests {
    let post = |author, when, text: &str| Post {
        author,
        when,
        text: text.into(),
        photos: vec![],
    };
    Requests {
        items: vec![
            Request {
                id: 821,
                subject: "Gallery lighting".into(),
                closed: false,
                posts: vec![
                    post(
                        ME,
                        at(0, 8, 30),
                        "The last two lamps in room three went out during the tour.",
                    ),
                    post(
                        5,
                        at(0, 9, 15),
                        "I’ve reset the timer. Could you send a picture of the wall by the door?",
                    ),
                ],
            },
            Request {
                id: 820,
                subject: "Map labels".into(),
                closed: false,
                posts: vec![post(
                    ME,
                    at(-1, 16, 12),
                    "Can we print a second set of large labels for the hall?",
                )],
            },
            Request {
                id: 819,
                subject: "School entrance".into(),
                closed: true,
                posts: vec![
                    post(ME, at(-2, 8, 10), "Could you put a sign at the side gate?"),
                    post(5, at(-2, 9, 5), "The arrow is up and the gate is open."),
                ],
            },
        ],
    }
}
impl Data {
    fn help_post(
        &mut self,
        id: Option<u64>,
        subject: &str,
        text: String,
        photos: Vec<Photo>,
    ) -> u64 {
        let mut request =
            if let Some(index) = self.support.items.iter().position(|r| Some(r.id) == id) {
                self.support.items.remove(index)
            } else {
                Request {
                    id: self.id(),
                    subject: subject.trim().into(),
                    closed: false,
                    posts: vec![],
                }
            };
        let id = request.id;
        request.posts.push(Post {
            author: ME,
            when: now(),
            text,
            photos,
        });
        self.support.items.insert(0, request);
        self.changed();
        id
    }
    fn toggle_resolved(&mut self, id: u64) {
        if let Some(request) = self.support.items.iter_mut().find(|r| r.id == id) {
            request.closed = !request.closed;
            self.changed();
        }
    }
}

fn message(post: &Post, data: &Data) -> Container<Box<dyn Widget>> {
    let s = space();
    let mut body = Column::new().with_gap(s.s2);
    if !post.text.is_empty() {
        body = body.push(Text::new(&post.text));
    }
    for photo in &post.photos {
        body = body
            .push_sized(
                Container::new(Image::new(picture(photo.scene)).with_alt(&photo.name))
                    .with_max_width(s.s8 * 8.)
                    .with_fill(),
                Sizing::shrink().with_height(Length::Fixed(s.s8 * 5.)),
            )
            .push(Text::new(&photo.name).tone(Tone::Neutral));
    }
    let (author, side) = if post.author == ME {
        ("You", BubbleSide::Outgoing)
    } else {
        (data.person(post.author).name, BubbleSide::Incoming)
    };
    let header = Text::new(format!("{author}  ·  {}", post.when.short())).tone(Tone::Neutral);
    padded(
        MessageBubble::new(side, body).with_header(header),
        s.s4,
        s.s2,
    )
}

struct Reply {
    input: Shared<PromptInput>,
    photos: Vec<Photo>,
}
pub struct Support {
    desk: Desk,
    columns: Shared<PageColumns>,
    list: Shared<List>,
    new: Shared<Button>,
    toggle: Shared<Button>,
    subject: Shared<TextBox>,
    attach: Shared<MenuButton>,
    detail: Slot,
    selected: Option<u64>,
    replies: HashMap<Option<u64>, Reply>,
    shown: Option<(Option<u64>, usize, bool)>,
}

impl Support {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let list = shared(
            List::new(vec![])
                .with_variant(ListVariant::Inset)
                .with_label("Support requests"),
        );
        let new = shared(Button::new("New request"));
        let detail = slot(Space::fill());
        let columns = shared(
            PageColumns::new()
                .column(
                    PageColumn::new("Support", list.clone())
                        .with_width(300., 360., 480.)
                        .with_tools(new.clone()),
                )
                .column(
                    PageColumn::new(
                        "",
                        Container::new(detail.clone())
                            .with_fill()
                            .with_max_width(800.),
                    )
                    .with_width(360., 720., 2000.),
                ),
        );
        let selected = desk.store.borrow().support.items.first().map(|r| r.id);
        let screen = Self {
            desk,
            columns: columns.clone(),
            list,
            new,
            toggle: shared(Button::new("Resolve")),
            subject: shared(
                TextBox::new()
                    .with_label("Subject")
                    .with_placeholder("What do you need help with?"),
            ),
            attach: shared(MenuButton::new("Picture", [])),
            detail,
            selected,
            replies: HashMap::new(),
            shown: None,
        };
        (screen, columns)
    }
    fn select(&mut self, id: Option<u64>) {
        self.selected = id;
        self.columns.borrow_mut().show(1);
        self.refresh();
    }
    fn compose(&mut self, root: &mut Root) {
        let Some(reply) = self.replies.get_mut(&self.selected) else {
            return;
        };
        let mut input = reply.input.borrow_mut();
        if let Some(id) = self
            .attach
            .borrow_mut()
            .take_activated()
            .and_then(|id| id.parse().ok())
        {
            let data = self.desk.store.borrow();
            if let Some(file) = data.file(id) {
                if let Stored::Picture(scene) = file.what {
                    let name = file.name.clone();
                    if !input.attachments().contains(&name) {
                        input.add_attachment(&name);
                        reply.photos.push(Photo { name, scene });
                        root.repaint();
                    }
                }
            }
        }
        let Some(post) = input.take_submitted() else {
            reply
                .photos
                .retain(|p| input.attachments().contains(&p.name));
            return;
        };
        let mut data = self.desk.store.borrow_mut();
        let mut title = self.subject.borrow_mut();
        let missing = self.selected.is_none() && title.value().trim().is_empty();
        if !data.online || missing {
            input.set_value(post.text);
            for name in post.attachments {
                input.add_attachment(name);
            }
            self.desk.trouble(if missing {
                "Add a subject before sending."
            } else {
                "Reconnect to send. Your draft is saved."
            });
            return;
        }
        let id = data.help_post(
            self.selected,
            title.value(),
            post.text,
            std::mem::take(&mut reply.photos),
        );
        if self.selected.is_none() {
            title.set_value("");
        }
        self.selected = Some(id);
        root.repaint();
    }
}
impl Screen for Support {
    fn open(&mut self, _: &Target) {
        let data = self.desk.store.borrow();
        let items = data
            .files
            .iter()
            .filter(|f| matches!(f.what, Stored::Picture(_)))
            .map(|f| MenuItem::action(f.id.to_string(), &f.name));
        *self.attach.borrow_mut() = MenuButton::new("Picture", items)
            .with_layers(Rc::new(RefCell::new(LayerStack::default())));
    }
    fn deep(&self) -> bool {
        self.columns.borrow().shown() > 0
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if self.new.borrow_mut().was_clicked() {
            self.select(None);
            root.repaint();
            return;
        }
        if self.list.borrow_mut().was_activated() {
            let id = self
                .list
                .borrow()
                .selected_index()
                .and_then(|i| self.desk.store.borrow().support.items.get(i).map(|r| r.id));
            if id.is_some() {
                self.select(id);
                root.repaint();
            }
            return;
        }
        if self.toggle.borrow_mut().was_clicked() {
            if self.desk.store.borrow().online {
                if let Some(id) = self.selected {
                    self.desk.store.borrow_mut().toggle_resolved(id);
                }
            } else {
                self.desk.trouble("Reconnect to change a request.");
            }
            return;
        }
        self.compose(root);
    }
    fn refresh(&mut self) {
        let data = self.desk.store.borrow();
        let items = &data.support.items;
        let request = items.iter().find(|r| Some(r.id) == self.selected);
        let closed = request.is_some_and(|r| r.closed);
        let key = (self.selected, request.map_or(0, |r| r.posts.len()), closed);
        if self.shown == Some(key) {
            return;
        }
        self.shown = Some(key);
        let rows = items
            .iter()
            .map(|r| {
                let recent = r.posts.last().map_or_else(String::new, |p| p.when.short());
                ListRowItem::new(r.id.to_string(), &r.subject)
                    .with_description(format!("#{}  ·  {recent}", r.id))
                    .with_meta(r.status())
                    .with_selected(Some(r.id) == self.selected)
            })
            .collect();
        self.list.borrow_mut().set_items(rows);
        let s = space();
        let reply = self.replies.entry(self.selected).or_insert_with(|| Reply {
            input: shared(
                PromptInput::new()
                    .with_label("Message")
                    .with_placeholder("Write to support…")
                    .with_min_lines(2)
                    .with_tool(self.attach.clone()),
            ),
            photos: vec![],
        });
        let mut body = Column::new().with_gap(s.s2);
        if let Some(request) = request {
            self.columns
                .borrow_mut()
                .set_title(1, request.subject.clone());
            self.toggle
                .borrow_mut()
                .set_label(if closed { "Reopen" } else { "Resolve" });
            let tools = Row::new()
                .with_gap(s.s2)
                .push_sized(
                    Text::new(format!("#{}", request.id)).tone(Tone::Neutral),
                    rest(),
                )
                .push(Badge::new(request.status()))
                .push(self.toggle.clone());
            let id = request.id;
            let store = self.desk.store.clone();
            let mut history = WidgetList::new(
                0..request.posts.len(),
                move |&i: &usize| -> Box<dyn Widget> {
                    let data = store.borrow();
                    match data
                        .support
                        .items
                        .iter()
                        .find(|r| r.id == id)
                        .and_then(|r| r.posts.get(i))
                    {
                        Some(post) => Box::new(message(post, &data)),
                        None => Box::new(Space::fill()),
                    }
                },
            )
            .with_label("Support conversation");
            history.scroll_to(&request.posts.len().saturating_sub(1), RowAlign::End);
            body = body
                .push_sized(padded(tools, s.s4, s.s2), rest())
                .push_sized(history, Sizing::fill());
        } else {
            self.columns.borrow_mut().set_title(1, "New request");
            let field = FormRow::new("Subject", self.subject.clone()).with_label_above();
            body = body.push_sized(padded(field, s.s4, s.s3), rest());
        }
        if !closed {
            body = body.push_sized(padded(reply.input.clone(), s.s4, s.s3), rest());
        }
        put(&self.detail, body);
    }
}
