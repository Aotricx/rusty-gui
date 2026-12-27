//! Local choices for Mail and Chat. The assistant uses entries from Files.
use super::{data::*, parts::*};
use rusty_gui::prelude::*;

const SAMPLES: &[(&str, u64)] = &[
    ("Lighting plan.pdf", 1_840_000),
    ("Room 3.png", 1_400_000),
    ("Prices.csv", 4_100),
    ("Names.txt", 1_200),
    ("Panorama.jpg", 16_400_000),
    ("Layout.exe", 210_000),
];

pub fn sample(name: &str) -> Option<Attached> {
    SAMPLES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, size)| Attached::new(name, *size))
}

impl Attached {
    pub fn check(&self, already: usize) -> Result<(), String> {
        if already >= 3 {
            return Err("Up to 3 files. Remove a file to add another.".into());
        }
        if self.bytes > 10_000_000 {
            return Err(format!(
                "{} is {}. Choose a file up to 10 MB.",
                self.name,
                size(self.bytes)
            ));
        }
        let extension = self
            .name
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(
            extension.as_str(),
            "jpg" | "jpeg" | "png" | "pdf" | "md" | "csv" | "txt" | "wav"
        ) {
            return Err(
                "File type unavailable. Choose a picture, PDF, text, CSV or WAV file.".into(),
            );
        }
        Ok(())
    }
}

pub struct Picker {
    choices: Shared<List>,
    message: Slot,
}

impl Picker {
    pub fn open(desk: &Desk) -> Self {
        let rows = SAMPLES
            .iter()
            .map(|&(name, bytes)| ListRowItem::new(name, name).with_meta(size(bytes)));
        let choices = shared(
            List::new(rows.collect())
                .with_label("Sample files")
                .with_variant(ListVariant::Plain),
        );
        let message = slot(Text::new("Up to 3 files, 10 MB each.").tone(Tone::Neutral));
        let form = Column::new()
            .with_gap(space().s2)
            .push_sized(message.clone(), rest())
            .push_sized(choices.clone(), rest());
        desk.ask(
            "attach",
            Dialog::new("Attach a file").with_fitted_content(form, Some(choices.id())),
        );
        Self { choices, message }
    }

    pub fn take<'a>(
        picker: &mut Option<Self>,
        root: &mut Root,
        mut names: impl ExactSizeIterator<Item = &'a str>,
    ) -> Option<Attached> {
        let this = picker.as_ref()?;
        if root.take_answer("attach").is_some() || !root.is_dialog_open() {
            *picker = None;
            return None;
        }
        if !this.choices.borrow_mut().was_activated() {
            return None;
        }
        let (name, bytes) = *SAMPLES.get(this.choices.borrow().selected_index()?)?;
        let file = Attached::new(name, bytes);
        let count = names.len();
        let problem = if names.any(|n| n == name) {
            Some(format!("{name} is already attached."))
        } else {
            file.check(count).err()
        };
        if let Some(why) = problem {
            put(&this.message, Text::new(why).tone(Tone::Warning));
            root.repaint();
            return None;
        }
        root.close_dialog();
        *picker = None;
        Some(file)
    }
}
