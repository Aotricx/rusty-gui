//! Address entry. Use --compact or --light for a phone layout or light theme.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn people() -> WindowRoot<Column> {
    let recipients = shared(
        TagInput::new(["Mary"])
            .with_identities([
                IdentityToken::new("ada", "Ada Lovelace", "ada@example.com")
                    .with_avatar(Avatar::new("Ada Lovelace")),
                IdentityToken::new("grace", "Grace Hopper", "grace@example.com")
                    .with_avatar(Avatar::new("Grace Hopper")),
            ])
            .with_label("Recipients")
            .with_tokenizer(recipient_tokens)
            .with_edit_on_backspace(true)
            .with_validation(|text| {
                if text.contains('@') {
                    Ok(())
                } else {
                    Err("Add an address".into())
                }
            })
            .with_placeholder("Name or email address"),
    );
    let hint = shared(Text::new("Add an address for Mary."));
    let page = Column::new()
        .push(SectionTitle::new("Invite people"))
        .push(Text::new("To").weight(FontWeight::Medium))
        .push(recipients.clone())
        .push(hint.clone())
        .push(
            Text::new("Choose a name to edit it. Use the cross to remove it.").tone(Tone::Neutral),
        );
    WindowRoot::new(Column::new().push_sized(Scrollable::new(page), Sizing::fill())).on_event(
        move |_, _| {
            let mut tags = recipients.borrow_mut();
            if tags.take_changed() {
                let message = tags
                    .tags()
                    .enumerate()
                    .find_map(|(i, name)| {
                        tags.invalid_reason(i)
                            .map(|why| format!("{why} for {name}."))
                    })
                    .unwrap_or_else(|| format!("{} recipients", tags.tags().count()));
                hint.borrow_mut().set_text(message);
            }
        },
    )
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|s| s == flag);
    let compact = has("--compact");
    let theme = if has("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let width = if compact { 320 } else { 580 };
    let height = 650;
    if let Some(i) = args.iter().position(|s| s == "--snapshot") {
        let path = args.get(i + 1).ok_or("Missing snapshot path")?;
        let mut host = HeadlessHost::new(people(), theme, width, height, 2., compact);
        host.press_key(Key::Tab);
        let issues = host.audit();
        assert!(issues.is_empty(), "{issues:#?}");
        return host
            .render_to_png(path)
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    run_window(
        WindowConfig::desktop("People", width, height, theme),
        people(),
    )
}
