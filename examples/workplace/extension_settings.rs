//! Saved preferences belong to the installed extension, including when it is off.
use super::{data::*, parts::*};
use rusty_gui::{ipc::JsonValue, prelude::*};

const TIDES: &str = r#"[
 {"type":"input","id":"title","label":"Home harbour","value":"Cove Point"},
 {"type":"number","id":"minutes","label":"Minutes ahead","hint":"How early to show a reminder","value":"15"},
 {"type":"choice","id":"mode","label":"Show reminders for","items":["Both tides","High water","Low water"],"value":0},
 {"type":"switch","id":"notify","label":"Show reminders","value":true},
 {"type":"tags","id":"places","label":"Other harbours","hint":"Press Enter after each name.","value":["Sand Bay","North Quay"]}
]"#;

const GENERAL: &str = r#"[
 {"type":"input","id":"title","label":"Workspace name","value":"Gallery"},
 {"type":"number","id":"minutes","label":"Refresh interval","hint":"In minutes","value":"30"},
 {"type":"choice","id":"mode","label":"Activity","items":["All events","Only problems"]},
 {"type":"switch","id":"notify","label":"Show notifications","value":true},
 {"type":"tags","id":"places","label":"Teams","hint":"Press Enter after each name.","value":["Front desk"]}
]"#;

pub struct ExtensionSettings {
    desk: Desk,
    columns: Shared<PageColumns>,
    body: Slot,
    selected: Option<&'static str>,
    form: DataPanel,
    save: Shared<Button>,
}
impl ExtensionSettings {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "Extension settings",
            Scrollable::new(page(body.clone(), 680.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                body,
                selected: None,
                form: DataPanel::default(),
                save: main_button("Save settings"),
            },
            columns,
        )
    }

    fn unavailable(&mut self) {
        self.selected = None;
        self.form = DataPanel::default();
        put(
            &self.body,
            Text::new("This extension is no longer installed."),
        );
    }
}
impl Screen for ExtensionSettings {
    fn deep(&self) -> bool {
        true
    }
    fn open(&mut self, target: &Target) {
        let Target::Page(_, index) = target else {
            return;
        };
        let store = self.desk.store.clone();
        let data = store.borrow();
        let Some(e) = data.extensions.get(*index as usize).filter(|e| e.installed) else {
            self.unavailable();
            return;
        };
        self.selected = Some(e.id);
        let source = if e.id == "timer" { TIDES } else { GENERAL };
        let empty = Default::default();
        let saved = data.extension_storage.settings(e.id).unwrap_or(&empty);
        let (form, view) =
            DataPanel::read(source, &Theme::default_dark(), &Default::default(), saved);
        self.form = form;
        let s = space();
        let content = Column::new()
            .with_gap(s.s5)
            .push_sized(PageHeader::new(e.name), rest())
            .push_sized(view, rest())
            .push_sized(Rule::horizontal(), rest())
            .push(self.save.clone());
        put(&self.body, content);
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) || !self.save.borrow_mut().was_clicked() {
            return;
        }
        let Some(id) = self.selected else { return };
        let values = self.form.values();
        let title = values
            .get("title")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .trim();
        let minutes = values
            .get("minutes")
            .and_then(JsonValue::as_str)
            .and_then(|s| s.trim().parse::<u8>().ok());
        let mut first = None;
        for (key, wrong, message) in [
            ("title", title.is_empty(), "Enter a name."),
            (
                "minutes",
                !matches!(minutes, Some(1..=60)),
                "Enter a whole number from 1 to 60.",
            ),
        ] {
            let field = self.form.set_error(key, if wrong { message } else { "" });
            if wrong {
                first = first.or(field);
            }
        }
        if let Some(field) = first {
            root.focus(field);
            root.repaint();
            return;
        }
        if self.form.skipped() != 0 {
            self.desk
                .trouble("Settings are incomplete. Nothing was saved.");
            return;
        }
        self.desk
            .store
            .borrow_mut()
            .save_extension_settings(id, values);
        self.desk.say("Settings saved", None);
    }
    fn refresh(&mut self) {
        if self.selected.is_some_and(|id| {
            !self
                .desk
                .store
                .borrow()
                .extensions
                .iter()
                .any(|e| e.id == id && e.installed)
        }) {
            self.unavailable();
        }
    }
}
