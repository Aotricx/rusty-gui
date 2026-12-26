//! A small app to start from: a list with a form, a question before something is deleted, and
//! settings that are remembered. The same code runs in a window and in a browser.
use rusty_gui::{platform::saved, prelude::*};
use std::io;

/// The folder on disk, or the key in the browser, that this app saves under.
const NAME: &str = "my-app";

/// The widget at the root of the window.
pub type App = WindowRoot<Column>;

/// The app as the person left it. `dark` counts until they choose for themselves.
pub fn open(dark: bool) -> App {
    let dark = saved::read(NAME, "dark").map_or(dark, |word| word == "yes");
    let tasks = saved::read(NAME, "tasks").unwrap_or_default();
    let tasks = tasks.lines().map(String::from).collect();
    app(dark, tasks, |name, text| saved::write(NAME, name, text))
}

/// Builds the window. `save` gets what should be there next time, so a test can look at it.
pub fn app(
    dark: bool,
    mut tasks: Vec<String>,
    save: impl Fn(&str, &str) -> io::Result<()> + 'static,
) -> App {
    // The controls. `shared` keeps a hold on one that the page below takes in.
    let field = shared(TextBox::new().with_placeholder("Water the plants"));
    let add = shared(Button::new("Add").with_variant(ButtonVariant::Primary));
    let list = shared(List::new(rows(&tasks)).with_label("Tasks"));
    let remove = shared(Button::new("Remove").with_variant(ButtonVariant::Danger));
    let lights = shared(Switch::new("").with_checked(dark));
    let status = shared(Text::new("Add a task, or choose one to remove it."));

    // Where they stand. The list gets the room that is left.
    let page = Column::new()
        .push(FormRow::new("New task", field.clone()))
        .push(Row::new().push(add.clone()).push(remove.clone()))
        .push(status.clone())
        .push_sized(list.clone(), Sizing::fill())
        .push(FormRow::new("Dark", lights.clone()));

    // What happens. This runs after every event.
    WindowRoot::new(page)
        .with_theme(theme(dark))
        .on_event(move |screen, _| {
            let say = |words: String| status.borrow_mut().set_text(words);
            let mut result = Ok(());

            if add.borrow_mut().was_clicked() | field.borrow_mut().was_submitted() {
                let task = field.borrow().value().trim().to_string();
                field.borrow_mut().set_error(task.is_empty());
                if task.is_empty() {
                    say("Type what there is to do first.".into());
                } else {
                    say(format!("Added {task}."));
                    tasks.push(task);
                    field.borrow_mut().set_value("");
                    list.borrow_mut().set_items(rows(&tasks));
                    result = save("tasks", &tasks.join("\n"));
                }
            }

            let chosen = list.borrow().selected_index();
            if remove.borrow_mut().was_clicked() {
                match chosen {
                    Some(at) => screen.show(
                        "remove",
                        Dialog::new("Remove this task?")
                            .with_description(tasks[at].clone())
                            .with_actions("Keep", "Remove it")
                            .with_danger(),
                    ),
                    None => say("Choose a task in the list first.".into()),
                }
            }
            if let (Some(DialogResult::Confirmed), Some(at)) =
                (screen.take_answer("remove"), chosen)
            {
                say(format!("Removed {}.", tasks.remove(at)));
                list.borrow_mut().set_items(rows(&tasks));
                result = save("tasks", &tasks.join("\n"));
            }

            let dark = lights.borrow().is_checked();
            if screen
                .theme()
                .is_some_and(|now| (now.mode == ThemeMode::Dark) != dark)
            {
                screen.set_theme(theme(dark));
                result = save("dark", if dark { "yes" } else { "no" });
            }
            if let Err(error) = result {
                say(format!("This could not be saved: {error}"));
            }
        })
}

fn rows(tasks: &[String]) -> Vec<ListRowItem> {
    // The first part tells rows apart, so what is selected stays selected when others come.
    tasks
        .iter()
        .map(|task| ListRowItem::new(task, task))
        .collect()
}

fn theme(dark: bool) -> Theme {
    if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    }
}

/// What the page in the browser starts.
#[cfg(target_arch = "wasm32")]
mod page {
    use super::{App, open};
    use rusty_gui::{Theme, platform::portable::PortableHost};

    rusty_gui::export_portable!(App, create);

    fn create(dark: bool, _still: bool, _route: &str) -> PortableHost<App> {
        PortableHost::new(open(dark), Theme::default_dark())
    }
}
