# Everyday tasks

What nearly every application does after its first window: a page that scrolls, a list that changes, data that is kept, shortcuts, light and dark, and a table with a filter. Each part is a few lines to copy. They build on [Getting started](getting-started.md).

| You want to | Go to |
| --- | --- |
| Place fields and buttons so that they use the width | [A page and its rows](#a-page-and-its-rows) |
| Show controls for a list that grows and shrinks | [A list that changes](#a-list-that-changes) |
| Let a text or a button say how things stand | [Words that follow a value](#words-that-follow-a-value) |
| Keep data until the next start | [Keep a list](#keep-a-list) |
| React to Ctrl+F or Delete | [Shortcuts](#shortcuts) |
| Give a text editor Undo and Redo buttons | [Undo on a phone](#undo-on-a-phone) |
| Offer light and dark, or your own colors | [Light, dark and your colors](#light-dark-and-your-colors) |
| Filter thousands of rows | [A table with a filter](#a-table-with-a-filter) |
| Ask before something is deleted | [Ask first](#ask-first) |
| Check it without a window | [Test what a person does](#test-what-a-person-does) |

## A page and its rows

```rust
use rusty_gui::prelude::*;

let search = shared(SearchField::new().with_label("Filter"));
let add = shared(Button::new("Add").with_variant(ButtonVariant::Primary));

let page = Column::new()
    .push(PageHeader::new("Recipes"))
    .push(
        Row::new()
            .with_align(Alignment::Center)
            .push_sized(search.clone(), Sizing::fill())
            .push(add.clone()),
    )
    .push(FormRow::new("Portions", NumberField::new(1., 12., 4.)));

let screen = WindowRoot::scrolling(page);
# drop(screen);
```

- **`push`** gives a child the size it wants. **`push_sized(child, Sizing::fill())`** gives it the room that is left: the width in a row, the height in a column.
- **`WindowRoot::scrolling`** is for a page that may be longer than the window. `WindowRoot::new` is for one that fills it, such as a table or a list that scrolls by itself. Use one of them, not both: on a phone nobody should have to find out which of two areas a finger scrolls.
- **`Grid::fitting(320.)`** puts its children side by side as long as each has 320 pixels, and below each other on a phone.

## A list that changes

Keep the container with `shared` and add to it or take from it while it is shown:

```rust
use rusty_gui::prelude::*;

let list = shared(Column::new());
let page = Column::new().push(SectionTitle::new("Shopping")).push(list.clone());

let mut boxes: Vec<Shared<Checkbox>> = Vec::new();
for name in ["Bread", "Milk", "Tea"] {
    let check = shared(Checkbox::new(name));
    list.borrow_mut().add(check.clone());
    boxes.push(check);
}
// Later: what is done goes, and the keyboard stays where it is.
if let Some(done) = boxes.iter().position(|check| check.borrow().is_checked()) {
    list.borrow_mut().remove(done);
    boxes.remove(done);
}
assert_eq!(list.borrow().len(), 3);
# drop(page);
```

That is right for some dozens of controls. For rows of text take [`List`](../AI-GUIDE.md) and give it the new rows with `set_items`. For thousands take `VirtualList`, or `WidgetList` when each row has controls. They only build what is in view.

## Words that follow a value

`follow` keeps a widget up to date by itself. Give it the widget and what to do with it before it is shown:

```rust
use rusty_gui::prelude::*;

let editing = shared(Checkbox::new("Arrange the cards"));
let field = shared(TextBox::new());

let page = Column::new()
    .push(editing.clone())
    .push(field.clone())
    .push(follow(Text::new(""), {
        let field = field.clone();
        move |line| line.set_text(format!("{} letters", field.borrow().value().chars().count()))
    }))
    .push(follow(Button::new(""), move |button| {
        let on = editing.borrow().is_checked();
        button.set_label(if on { "Done" } else { "Arrange" });
    }));
# drop(page);
```

It runs after every event the window handles, so read a value there and leave slow work out. To ask such a button `was_clicked()`, follow a clone of its `shared` handle.

## Keep a list

`platform::saved` keeps text under a name: in the folder the system has for settings, or in the storage of the browser. `rows_to_text` turns a list into text and `text_to_rows` turns it back.

```rust,no_run
use rusty_gui::platform::saved::{self, rows_to_text, text_to_rows};

const APP: &str = "recipes";

struct Recipe {
    name: String,
    portions: u32,
}

fn load() -> Vec<Recipe> {
    let text = saved::read(APP, "recipes").unwrap_or_default();
    let recipe = |row: &Vec<String>| {
        let [name, portions, ..] = row.as_slice() else { return None };
        Some(Recipe { name: name.clone(), portions: portions.parse().ok()? })
    };
    text_to_rows(&text).iter().filter_map(recipe).collect()
}

fn save(recipes: &[Recipe]) -> std::io::Result<()> {
    let rows = recipes.iter().map(|r| [r.name.clone(), r.portions.to_string()]);
    saved::write(APP, "recipes", &rows_to_text(rows))
}
```

Save after each change instead of at the end, as a phone may stop an application at any time. Show the error of `write` to the person: the disk may be full. Passwords belong into `platform::keystore`.

## Shortcuts

Ask for a key in `on_event`:

```rust
use rusty_gui::prelude::*;

let search = shared(SearchField::new().with_label("Filter"));
let page = Column::new().push(search.clone());
let screen = WindowRoot::new(page).on_event(move |screen, event| {
    if event.is_key("secondary-f") {
        screen.focus(search.borrow().id());
    }
    if event.is_key("delete") && !screen.was_taken() {
        // Remove the chosen row.
    }
});
# drop(screen);
```

- **`secondary`** is Command on a Mac and Ctrl elsewhere. Put `shift` and `alt` before the key: `"secondary-shift-z"`.
- **`was_taken()`** says whether a control has used the key already. Ask it for keys without Ctrl or Command, or Delete in a text field also deletes the row.
- When people should choose the keys themselves, take `Keymap` and [`ShortcutRecorder`](studio.md).

## Undo on a phone

A button can share the undo history of a `TextEditor` or `TextBox` with the
keyboard. Give focus back so the person can carry on typing at the restored
selection. For a Redo button use `can_redo()` and `redo()`.

```rust
use rusty_gui::prelude::*;

let note = shared(TextEditor::new().with_label("Note"));
let undo = shared(Button::new("Undo").with_disabled(true));
let page = Column::new()
    .push_sized(note.clone(), Sizing::fill())
    .push(undo.clone());
let screen = WindowRoot::new(page).on_event(move |screen, _| {
    if undo.borrow_mut().was_clicked() && note.borrow_mut().undo() {
        screen.focus(note.borrow().id());
    }
    undo.borrow_mut().set_disabled(!note.borrow().can_undo());
});
# drop(screen);
```

Use `set_value` when opening a different note. It clears the previous
history. To make a change that Undo can reverse, use `replace_bytes` instead.

## Light, dark and your colors

```rust
use rusty_gui::prelude::*;

/// The colors of the company, light and dark, from the one color of its logo.
fn colors(dark: bool) -> Theme {
    Theme::generate(
        "Harbor",
        "#0f766e",
        ThemeMode::dark_if(dark),
        CornerStyle::Soft,
        Density::Comfortable,
    )
}

let lights = shared(IconButton::new(IconName::Moon, "Light or dark"));
let page = Column::new().push(lights.clone());
let screen = WindowRoot::new(page)
    .with_theme(colors(true))
    .on_event(move |screen, event| {
        if lights.borrow_mut().was_clicked() || event.is_key("secondary-shift-l") {
            let dark = screen.theme().is_some_and(Theme::is_dark);
            screen.set_theme(colors(!dark));
        }
    });
# drop(screen);
```

`Theme::generate` makes every color readable on its background, whatever your color is. `Theme::dark_if(dark)` gives the look of the library. [Themes](themes.md) shows the ready ones.

## A table with a filter

```rust
use rusty_gui::prelude::*;

let orders: Vec<[String; 3]> = (0..50_000)
    .map(|n| [format!("{}", 10_000 + n), "Ada Lovelace".into(), "Oslo".into()])
    .collect();
let rows = move |words: &str| -> Vec<TableRow> {
    let words = words.to_lowercase();
    let found = orders.iter().filter(|order| {
        words.split_whitespace().all(|word| {
            order.iter().any(|cell| cell.to_lowercase().contains(word))
        })
    });
    // The first part tells rows apart, so what is chosen stays chosen.
    found.map(|order| TableRow::new(order[0].clone(), order.to_vec())).collect()
};
let columns = vec![
    TableColumn::new("number", "Order").with_sortable(true),
    TableColumn::new("customer", "Customer").with_sortable(true).with_width_fraction(2.),
    TableColumn::new("city", "City").with_sortable(true),
];
let table = shared(Table::new(columns, rows("")).with_label("Orders"));
let search = shared(SearchField::new().with_label("Filter"));

let page = Column::new()
    .push_sized(search.clone(), Sizing::shrink().with_width(Length::Fill))
    .push_sized(table.clone(), Sizing::fill());
let screen = WindowRoot::new(page).on_event(move |_, _| {
    if search.borrow_mut().take_changed() {
        let found = rows(search.borrow().value());
        table.borrow_mut().set_rows(found);
    }
    if let Some(number) = table.borrow_mut().take_activated_id() {
        println!("open order {number}");
    }
});
# drop(screen);
```

The table draws only the rows in view, and keeps its order and what is chosen when other rows come. A refresh lets you keep reading if you have scrolled away from the selection. Call `reveal_id` to jump to a particular row. Filtering still visits every row. On desktop, move slow filters to a worker and wake the window with a [`WindowHandle`](concepts.md#async-work).

## Ask first

```rust
use rusty_gui::prelude::*;

let remove = shared(Button::new("Remove").with_variant(ButtonVariant::Danger));
let page = Column::new().push(remove.clone());
let screen = WindowRoot::new(page).on_event(move |screen, _| {
    if remove.borrow_mut().was_clicked() {
        let dialog = Dialog::new("Remove this recipe?").with_actions("Keep", "Remove it").with_danger();
        screen.show("remove", dialog);
    }
    if screen.take_answer("remove") == Some(DialogResult::Confirmed) {
        println!("it is gone");
    }
});
# drop(screen);
```

## Test what a person does

```rust
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

let done = shared(Checkbox::new("Water the plants"));
let screen = WindowRoot::scrolling(Column::new().push(done.clone()));

let mut host = HeadlessHost::new(screen, Theme::dark_if(true), 390, 700, 2., true);
host.click_on("Water the plants")?;
assert!(done.borrow().is_checked());
host.press_keys("space")?;
assert!(!done.borrow().is_checked());
assert!(host.audit().is_empty());
# Ok::<(), String>(())
```

`click_on` finds a control by the name a screen reader says, and scrolls to it. `press_keys` presses a shortcut, `type_text` types, `render_to_png("app.png")` takes a picture, and `audit` looks for words that are cut, targets that are too small and colors that are hard to read. Run it once as wide as a desktop and once as narrow as a phone.
