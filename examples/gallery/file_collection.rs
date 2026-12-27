//! A virtualized file grid. Pass --list, --compact, --light or --snapshot PATH.
use super::responsive;
use rusty_gui::{scene::ImageData, theme_presets::data_color, *};
use std::sync::Arc;

/// A generated landscape used in place of a thumbnail from disk.
fn landscape(theme: &Theme) -> Option<Arc<ImageData>> {
    let sky = data_color(theme, 0);
    let sun = data_color(theme, 3);
    let hills = data_color(theme, 6);
    let mut pixels = Vec::with_capacity(240 * 160 * 4);
    for y in 0..160 {
        for x in 0..240 {
            let u = x as f32 / 240.;
            let v = y as f32 / 160.;
            let color = if v > 0.83 - 0.12 * (5. * u + 1.).cos() {
                hills.mix(sky, 0.35)
            } else if v > 0.65 + 0.06 * (8. * u).sin() + 0.05 * (4. * u).sin() {
                hills.mix(sun, 0.25)
            } else if v > 0.47 + 0.12 * (u * 9.).sin() {
                hills.mix(sun, 0.5)
            } else if (u - 0.64).hypot((v - 0.25) * 2. / 3.) < 0.09 {
                sun.mix(theme.palette.surface, 0.4)
            } else {
                sky.mix(sun, v)
            };
            pixels.extend_from_slice(&[color.r, color.g, color.b, color.a]);
        }
    }
    ImageData::new(240, 160, pixels).map(Arc::new)
}

pub(crate) fn main() -> Result<(), Box<dyn std::error::Error>> {
    let list = std::env::args().any(|s| s == "--list");
    let layout = if list {
        FileLayout::List
    } else {
        FileLayout::Grid
    };
    responsive::show(
        "Files",
        if list { (660, 508) } else { (690, 310) },
        move |theme, _| {
            let mut items: Vec<_> = [
                ("Design", "6 items", "Today"),
                ("Marsh.png", "425 KB", "Today"),
                ("Budget.csv", "44 KB", "Yesterday"),
                ("Launch brief.pdf", "1.3 MB", "Yesterday"),
                ("Website", "9 items", "Monday"),
                ("Walkthrough.mp4", "64 MB", "Monday"),
                ("Interview.wav", "14 MB", "Friday"),
                ("Archive.zip", "25 MB", "Friday"),
                ("Notes.md", "3 KB", "Mar 12"),
                ("Preview.tsx", "6 KB", "Mar 12"),
            ]
            .into_iter()
            .map(|(name, detail, modified)| FileItem {
                name: name.into(),
                detail: detail.into(),
                modified: modified.into(),
                folder: !name.contains('.'),
                thumbnail: if name.ends_with(".png") {
                    landscape(theme)
                } else {
                    None
                },
            })
            .enumerate()
            .map(|(i, item)| (i.to_string(), item))
            .collect();
            let mut view = FileCollection::new(vec![]).with_tab_entry(true);
            view.set_keyed(items.clone());
            view.set_layout(layout);
            view.select(Some(1));
            let field = shared(TextBox::new());
            let mut editing = None;
            WindowRoot::new(view)
                .with_margin(theme.spacing.s3)
                .on_event(move |window, _| {
                    if let Some(target) = window.child.take_context() {
                        editing = target.key;
                        field
                            .borrow_mut()
                            .set_value(items[target.index].1.name.clone());
                        window.show(
                            "rename",
                            Dialog::new("Rename item")
                                .with_actions("Cancel", "Rename")
                                .with_form(FormRow::new("Name", field.clone()), Some(field.id())),
                        );
                    }
                    if let Some(answer) = window.take_answer("rename") {
                        if answer == DialogResult::Confirmed {
                            let text = field.borrow().value().trim().to_owned();
                            if text.is_empty() {
                                field.borrow_mut().set_error(true);
                                return;
                            }
                            if let Some((_, item)) = items
                                .iter_mut()
                                .find(|(key, _)| Some(key) == editing.as_ref())
                            {
                                item.name = text;
                                window.child.set_keyed(items.clone());
                            }
                        }
                        field.borrow_mut().set_error(false);
                        window.close_dialog();
                    }
                })
        },
    )
}
