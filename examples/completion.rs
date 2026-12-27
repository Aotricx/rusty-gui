//! Type an @ followed by part of a name. Enter or Tab accepts and Escape dismisses.
mod choices;
use rusty_gui::prelude::*;

fn page() -> WindowRoot<Completion<TextEditor>> {
    let mut note = TextEditor::new()
        .with_label("Note")
        .with_value("Survey notes\n\nReview the map with ");
    note.set_caret(note.value().chars().count());
    WindowRoot::new(Completion::new(note).with_tab_accept(true)).on_event(|page, _| {
        let field = &mut page.child;
        let editor = field.editor();
        let text = editor.value();
        let end = text
            .char_indices()
            .nth(editor.caret())
            .map_or(text.len(), |(at, _)| at);
        let Some(start) = text[..end].rfind('@') else {
            return;
        };
        let query = text[start + 1..end].to_lowercase();
        let Some(ticket) = field.begin(start..end) else {
            return;
        };
        let matches = [
            (
                "ada",
                "Ada Lovelace",
                "Field research",
                AvatarStatus::Online,
            ),
            ("alan", "Alan Turing", "Analysis", AvatarStatus::Idle),
            ("annie", "Annie Easley", "Mapping", AvatarStatus::Busy),
        ]
        .into_iter()
        .filter(|(_, name, _, _)| name.to_lowercase().starts_with(&query))
        .map(|(id, name, detail, status)| {
            CompletionItem::from_suggestion(
                Suggestion::new(id, name)
                    .with_avatar(Avatar::new(name).with_status(status))
                    .with_detail(detail),
            )
            .with_text(format!("@{name} "))
        })
        .collect();
        field.supply(ticket, matches);
    })
}
fn main() {
    choices::show("completion", "Mention", (580, 330), 362, page, |host| {
        host.focused = Some(host.widget.id());
        host.press_key(Key::End);
        host.type_text("@a");
    });
}
