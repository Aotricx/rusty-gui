//! The extension describes content. Only this host chooses which local actions to honour.
use super::{data::*, parts::*, pictures};
use rusty_gui::{ipc::JsonValue, prelude::*, untrusted::display_text};
use std::collections::BTreeMap;

const TIDES: &str = r#"[
 {"type":"grid","children":[
   {"type":"picture","key":"pier","caption":"East pier · Zoom","label":"Water marks on the harbour posts"},
   {"type":"svg","label":"Rising tide approaching high water","source":"<svg viewBox='0 0 240 120' width='240' height='120'><path fill='currentColor' opacity='.12' d='M8 98 C94 98 101 20 180 20 Q210 20 232 40 V110 H8 Z'/><path fill='none' stroke='currentColor' stroke-width='3' d='M8 98 C94 98 101 20 180 20 Q210 20 232 40'/><circle cx='180' cy='20' r='6' fill='currentColor'/></svg>"}
 ]},
 {"type":"text","label":"Rising toward high water · 3.8 m"},
 {"type":"heading","label":"Where will you be?"},
 {"type":"list","label":"Landing","id":"pier","items":["East pier","West pier"],"value":0},
 {"type":"input","label":"Reminder name","id":"name"},
 {"type":"button","id":"add","style":"main","label":"Add reminder"},
 {"type":"link","id":"guide","label":"Harbour guide","url":"https://example.com/harbour"},
 {"type":"button","style":"quiet","id":"picture","label":"Refresh picture"}
]"#;

const POLLS: &str = r#"[
 {"type":"text","label":"Your latest poll question also appears on Home."},
 {"type":"multiline","id":"name","label":"Question"},
 {"type":"button","id":"create","style":"main","label":"Create poll"},
 {"type":"button","id":"refresh","label":"Refresh results","style":"quiet"},
 {"type":"live-count"},
 {"type":"heading","label":"Last poll · Best day to meet"},
 {"type":"badge","tone":"success","label":"Closed"},
 {"type":"progress","label":"Turnout","value":0.75},
 {"type":"table","label":"Votes by day","columns":["Day","Votes"],"rows":[["Tuesday","7"],["Friday","5"]]},
 {"type":"button","id":"close","label":"Close voting","style":"danger","disabled":true},
 {"type":"code","label":"Result data","language":"json","source":"{\n  \"Tuesday\": 7,\n  \"Friday\": 5\n}"}
]"#;

pub struct ExtensionPanel {
    desk: Desk,
    columns: Shared<PageColumns>,
    body: Slot,
    entries: Slot,
    content: Slot,
    selected: Option<&'static str>,
    panel: DataPanel,
    loading: Option<f32>,
}
impl ExtensionPanel {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let body = slot(Space::fill());
        let columns = beyond(PageColumn::new(
            "Extension panel",
            Scrollable::new(page(body.clone(), 680.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                body,
                entries: slot(Space::fill()),
                content: slot(Space::fill()),
                selected: None,
                panel: DataPanel::default(),
                loading: None,
            },
            columns,
        )
    }

    fn picture(&mut self, state: ImageState) {
        let images = BTreeMap::from([("pier".to_owned(), state)]);
        let view =
            self.panel
                .reread_with_states(TIDES, &Theme::default_dark(), &images, &BTreeMap::new());
        put(&self.content, view);
    }

    fn unavailable(&mut self) {
        self.loading = None;
        self.selected = None;
        self.panel = DataPanel::default();
        put(
            &self.body,
            EmptyState::new(
                "Panel unavailable",
                "Return to Extensions and turn on the extension.",
            ),
        );
    }
}
impl Screen for ExtensionPanel {
    fn deep(&self) -> bool {
        true
    }
    fn busy(&self) -> bool {
        self.loading.is_some()
    }
    fn open(&mut self, target: &Target) {
        self.loading = None;
        let Target::Page(_, i) = target else { return };
        let ext = self
            .desk
            .store
            .borrow()
            .extensions
            .get(*i as usize)
            .cloned();
        let Some(ext) = ext.filter(|e| e.panel_offer().is_some()) else {
            self.unavailable();
            return;
        };
        let mut images = BTreeMap::new();
        let source = match ext.id {
            "timer" => {
                images.insert("pier".to_owned(), pictures::picture(2));
                TIDES
            }
            "polls" => POLLS,
            _ => {
                self.unavailable();
                return;
            }
        };
        let (panel, view) =
            DataPanel::read(source, &Theme::default_dark(), &images, &BTreeMap::new());
        self.panel = panel;
        put(&self.content, view);
        self.selected = Some(ext.id);
        let page = Column::new()
            .with_gap(space().s4)
            .push_sized(PageHeader::new(ext.name), rest())
            .push_sized(self.content.clone(), rest())
            .push_sized(self.entries.clone(), rest());
        put(&self.body, page);
        self.refresh();
    }
    fn react(&mut self, root: &mut Root, event: &Event) {
        if went_back(&self.columns, &self.desk) {
            self.loading = None;
            return;
        }
        if let (Some(left), Event::Tick { dt_ms }) = (&mut self.loading, event) {
            *left -= dt_ms;
            if *left <= 0. {
                self.loading = None;
                let state = if self.desk.store.borrow().online {
                    ImageState::Ready(pictures::picture(2))
                } else {
                    ImageState::Unavailable
                };
                self.picture(state);
                root.repaint();
            }
        }
        root.take_answer("harbour-guide");
        if root.take_answer("visit-harbour") == Some(DialogResult::Confirmed) {
            self.desk.ask("harbour-guide", Dialog::new("Guide to the harbour")
                .with_body("East pier is beside the market. For the ferry, follow the waterfront to West pier."));
        }
        if let Some(url) = self.panel.take_link() {
            // Only a local guide is available in this example.
            if self.selected == Some("timer") && url == "https://example.com/harbour" {
                self.desk.ask(
                    "visit-harbour",
                    Dialog::new("Open this address?")
                        .with_body(url)
                        .with_actions("Cancel", "Open guide"),
                );
            }
            return;
        }
        let (Some(id), Some(action)) = (self.selected, self.panel.take_action()) else {
            return;
        };
        if !self
            .desk
            .store
            .borrow()
            .extensions
            .iter()
            .any(|e| e.id == id && e.panel_offer().is_some())
        {
            self.unavailable();
            return;
        }
        if id == "timer" && action == "picture" {
            self.loading = Some(600.);
            self.picture(ImageState::Loading);
            root.repaint();
            return;
        }
        if id == "polls" && action == "refresh" {
            let refreshed = POLLS.replace(
                r#"{"type":"live-count"}"#,
                r#"{"type":"text","label":"Results up to date"}"#,
            );
            let view = self.panel.reread(
                &refreshed,
                &Theme::default_dark(),
                &BTreeMap::new(),
                &BTreeMap::new(),
            );
            put(&self.content, view);
            root.repaint();
            return;
        }
        let values = self.panel.values();
        let name = values
            .get("name")
            .and_then(JsonValue::as_str)
            .unwrap_or("")
            .trim();
        let error = match (id, action.as_str()) {
            ("timer", "add") => "Give the reminder a name.",
            ("polls", "create") => "Write a question.",
            _ => return,
        };
        if name.is_empty() {
            if let Some(field) = self.panel.set_error("name", error) {
                root.focus(field);
            }
            return;
        }
        self.panel.set_error("name", "");
        let name = display_text(name);
        let entry = if id == "timer" {
            let pier = match values.get("pier").and_then(JsonValue::as_i64) {
                Some(0) => "East pier",
                Some(1) => "West pier",
                _ => return,
            };
            format!("{name} · {pier}")
        } else {
            name.into_owned()
        };
        self.desk.store.borrow_mut().add_record(id, entry);
        self.desk.say(
            if id == "timer" {
                "Reminder added"
            } else {
                "Poll created"
            },
            None,
        );
    }
    fn refresh(&mut self) {
        let Some(id) = self.selected else { return };
        let store = self.desk.store.clone();
        let data = store.borrow();
        if !data
            .extensions
            .iter()
            .any(|e| e.id == id && e.panel_offer().is_some())
        {
            self.unavailable();
            return;
        }
        let mut entries = Column::new().with_gap(space().s2);
        let records = data.extension_storage.records(id);
        if !records.is_empty() {
            entries = entries.push(SectionTitle::new(if id == "timer" {
                "Reminders"
            } else {
                "Polls"
            }));
            for entry in records.iter().rev() {
                entries = entries.push_sized(Text::new(entry), rest());
            }
        }
        put(&self.entries, entries);
    }
}
