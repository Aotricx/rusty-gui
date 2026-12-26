//! A message-driven app of ready controls: what happened is a message, `update` alone changes the
//! state, slow work is a `Task`, and one function shows the state in the controls.
//!
//!   cargo run --example message_driven
//!   cargo run --example message_driven -- --snapshot .private/evidence/messages.png --light

use rusty_gui::{
    platform::{WindowHandle, headless::HeadlessHost},
    prelude::*,
    runtime::{ReactiveApp, RuntimeDriver, Task},
};

/// What the app knows. Nothing here knows of a control.
struct Shelf {
    books: Vec<String>,
    looking: Option<String>,
    note: String,
}

enum Message {
    Add(String),
    Found(String, Option<u32>),
    Clear,
}

impl ReactiveApp for Shelf {
    type Message = Message;

    fn new() -> (Self, Task<Message>) {
        let shelf = Self {
            books: Vec::new(),
            looking: None,
            note: "Type the name of a book, such as Emma.".into(),
        };
        (shelf, Task::none())
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Add(name) if name.is_empty() => self.note = "Type a name first.".into(),
            Message::Add(name) => {
                self.note = format!("Looking for {name}...");
                self.looking = Some(name.clone());
                // On a thread of its own. Its result is a message like any other.
                return Task::blocking(move || {
                    let pages = look_up(&name);
                    Message::Found(name, pages)
                });
            }
            Message::Found(name, pages) => {
                self.looking = None;
                self.note = match pages {
                    Some(pages) => {
                        self.books.push(format!("{name}, {pages} pages"));
                        format!("Added {name}.")
                    }
                    None => format!("Nobody knows {name}."),
                };
            }
            Message::Clear => {
                self.books.clear();
                self.note = "The shelf is empty.".into();
            }
        }
        Task::none()
    }
}

/// Stands for a file, a database or a server.
fn look_up(name: &str) -> Option<u32> {
    let known = [("Emma", 474), ("Dracula", 418), ("Walden", 352)];
    let book = known.iter().find(|book| book.0.eq_ignore_ascii_case(name));
    book.map(|book| book.1)
}

/// The window: controls, the messages they send, and how they show the state.
fn window(mut app: RuntimeDriver<Shelf>, handle: &WindowHandle) -> WindowRoot<Column> {
    let name = shared(TextBox::new().with_placeholder("Emma"));
    let add = shared(Button::new("Add").with_variant(ButtonVariant::Primary));
    let clear = shared(Button::new("Clear"));
    let books = shared(List::new(Vec::new()).with_label("Books"));
    let note = shared(Text::new(""));
    let page = Column::new()
        .push(FormRow::new("Book", name.clone()))
        .push(Row::new().push(add.clone()).push(clear.clone()))
        .push(note.clone())
        .push_sized(books.clone(), Sizing::fill());

    let show = {
        let (add, clear) = (add.clone(), clear.clone());
        move |shelf: &Shelf| {
            add.borrow_mut().set_disabled(shelf.looking.is_some());
            clear.borrow_mut().set_disabled(shelf.books.is_empty());
            note.borrow_mut().set_text(shelf.note.clone());
            let rows = shelf.books.iter().map(|book| ListRowItem::new(book, book));
            books.borrow_mut().set_items(rows.collect());
        }
    };
    show(app.app());

    // A task that is done wakes the window, which then runs the lines below.
    let waker = handle.waker();
    app.mailbox().set_wake_hook(move || waker());
    WindowRoot::new(page).on_event(move |_, event| {
        if add.borrow_mut().was_clicked() | name.borrow_mut().was_submitted() {
            app.send(Message::Add(name.borrow().value().trim().to_string()));
            name.borrow_mut().set_value("");
        }
        if clear.borrow_mut().was_clicked() {
            app.send(Message::Clear);
        }
        app.dispatch_event(event); // for `subscription`, such as keys and timers
        if app.drain_until_idle(16) > 0 {
            show(app.app());
        }
    })
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let theme = if args.iter().any(|arg| arg == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let handle = WindowHandle::new();
    let Some(at) = args.iter().position(|arg| arg == "--snapshot") else {
        let root = window(RuntimeDriver::new(), &handle);
        let config = WindowConfig::desktop("Shelf", 600, 420, theme).with_handle(handle);
        return run_window(config, root);
    };
    let file = args.get(at + 1).ok_or("--snapshot needs a file name")?;
    let (mut app, _) = RuntimeDriver::deterministic_seeded(1);
    for book in ["Emma", "Walden"] {
        app.send(Message::Add(book.into()));
    }
    app.drain_until_idle(16);
    let compact = args.iter().any(|arg| arg == "--compact");
    let (wide, high) = if compact { (390, 600) } else { (600, 420) };
    let mut host = HeadlessHost::new(window(app, &handle), theme, wide, high, 2.0, compact);
    let findings = host.audit();
    assert!(findings.is_empty(), "{findings:#?}");
    let saved = host.render_to_png(file);
    saved.map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_book_is_looked_up_and_added() {
        // Tasks run here, in this thread, so nothing waits.
        let (app, _) = RuntimeDriver::deterministic_seeded(1);
        let root = window(app, &WindowHandle::new());
        let mut host = HeadlessHost::new(root, Theme::default_dark(), 600, 420, 2.0, false);
        host.click_on("Book").unwrap();
        host.type_text("emma");
        host.press_key(Key::Enter);
        let said = |host: &mut HeadlessHost<_>, words: &str| {
            assert!(host.accessibility_tree().find_by_name(words).is_some());
        };
        said(&mut host, "Added emma.");
        said(&mut host, "emma, 474 pages");
        host.click_on("Clear").unwrap();
        said(&mut host, "The shelf is empty.");
    }

    #[test]
    fn a_task_that_is_done_wakes_the_window() {
        let handle = WindowHandle::new();
        let root = window(RuntimeDriver::new(), &handle);
        let mut host = HeadlessHost::new(root, Theme::default_dark(), 600, 420, 2.0, false);
        host.click_on("Book").unwrap();
        host.type_text("Walden");
        host.click_on("Add").unwrap();
        while host
            .accessibility_tree()
            .find_by_name("Walden, 352 pages")
            .is_none()
        {
            handle.drain(|event| {
                host.dispatch(event);
            });
            std::thread::yield_now();
        }
    }
}
