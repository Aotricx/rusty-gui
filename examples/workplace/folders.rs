//! The commands of mail folders, and the question for a name.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

/// What can be done with a folder. Nobody renames the inbox, and what one writes stays in place.
pub fn commands(data: &Data, folder: &Folder) -> Vec<MenuItem> {
    let command = |id: &str, label: &str, disabled, danger| MenuItem::Action {
        id: id.into(),
        label: label.into(),
        shortcut_hint: None,
        danger,
        disabled,
    };
    let read = || {
        command(
            "read",
            "Mark all as read",
            data.unread_in(folder.id) == 0,
            false,
        )
    };
    let empty = |label| {
        let any = data.mails.iter().any(|m| m.folder == folder.id);
        command("empty", label, !any, true)
    };
    match folder.kind {
        FolderKind::Drafts | FolderKind::Sent => vec![],
        FolderKind::Inbox | FolderKind::Archive => vec![read()],
        FolderKind::Junk => vec![read(), MenuItem::Separator, empty("Delete all junk")],
        FolderKind::Trash => vec![read(), MenuItem::Separator, empty("Empty the trash")],
        FolderKind::Own => {
            let mut all = vec![command("rename", "Rename", false, false), read()];
            if folder.parent.is_none() {
                all.insert(0, command("new", "New folder inside", false, false));
            }
            all.push(MenuItem::Separator);
            all.push(command("delete", "Delete folder", false, true));
            all
        }
    }
}

enum Purpose {
    New(Option<&'static str>),
    Rename(&'static str),
}
/// The dialog that asks for the name of a folder.
pub struct Naming {
    purpose: Purpose,
    field: Shared<TextBox>,
    row: Shared<FormRow<Shared<TextBox>>>,
}
impl Naming {
    fn open(desk: &Desk, purpose: Purpose, title: String, name: &str, action: &str) -> Self {
        let field = shared(TextBox::new().with_value(name));
        field.borrow_mut().select_all();
        let row = shared(FormRow::new("Name", field.clone()).with_label_above());
        let first = Some(field.id());
        let dialog = Dialog::new(title).with_actions("Cancel", action);
        desk.ask("folder", dialog.with_form(row.clone(), first));
        Self {
            purpose,
            field,
            row,
        }
    }
    /// Asks for a new folder, inside another one if somebody chose it there.
    pub fn new_folder(desk: &Desk, inside: Option<&Folder>) -> Self {
        let title = match inside {
            Some(folder) => format!("New folder in {}", folder.name),
            None => "New folder".into(),
        };
        let purpose = Purpose::New(inside.map(|f| f.id));
        Self::open(desk, purpose, title, "", "Create")
    }
    pub fn rename(desk: &Desk, folder: &Folder) -> Self {
        let title = format!("Rename {}", folder.name);
        let purpose = Purpose::Rename(folder.id);
        Self::open(desk, purpose, title, &folder.name, "Rename")
    }
    /// Carries out the answer. A name that cannot be used stays in the field with the reason.
    pub fn react(asking: &mut Option<Self>, root: &mut Root, desk: &Desk) {
        let Some(open) = asking else { return };
        let sent = open.field.borrow_mut().was_submitted();
        match root.take_answer("folder") {
            Some(DialogResult::Confirmed) => {}
            None if sent => {}
            None => return,
            Some(_) => {
                *asking = None;
                return root.close_dialog();
            }
        }
        let field = open.field.borrow();
        let name = field.value();
        let mut data = desk.store.borrow_mut();
        let done = match open.purpose {
            Purpose::New(inside) => (data.new_mail_folder(name, inside))
                .map(|(_, undo)| (format!("{} created", name.trim()), undo)),
            Purpose::Rename(id) => (data.rename_mail_folder(id, name))
                .map(|undo| (format!("Renamed to {}", name.trim()), undo)),
        };
        drop((data, field));
        match done {
            Ok((words, undo)) => {
                desk.say(words, Some(undo));
                *asking = None;
                root.close_dialog();
            }
            Err(why) => {
                open.field.borrow_mut().set_error(true);
                open.row.borrow_mut().set_error(why);
                root.repaint();
            }
        }
    }
}
