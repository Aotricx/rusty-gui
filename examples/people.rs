//! Address entry. Use --compact or --light for a phone layout or light theme.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

// A wide landscape chosen as a profile picture.
fn landscape(theme: &Theme) -> std::sync::Arc<rusty_gui::scene::ImageData> {
    use rusty_gui::scene::ImageData;
    let (w, h) = (160, 100);
    let mut pixels = Vec::new();
    let p = &theme.palette;
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / w as f32;
            let v = y as f32 / h as f32;
            let color = if v > 0.7 + 0.13 * (u * 9.).cos() {
                p.text
            } else if v > 0.56 + 0.1 * (u * 12.).sin() {
                p.accent_ink
            } else if ((u - 0.6) * 1.6).powi(2) + (v - 0.34).powi(2) < 0.016 {
                p.surface
            } else {
                p.info.mix(p.warning, v)
            };
            pixels.extend([color.r, color.g, color.b, color.a]);
        }
    }
    ImageData::new(w, h, pixels)
        .unwrap_or_else(|| ImageData::from_solid(0, 0, p.bg))
        .into()
}

fn people(theme: &Theme) -> WindowRoot<Column> {
    let photo = landscape(theme);
    let recipients = shared(
        TagInput::new(["Mary"])
            .with_identities([
                IdentityToken::new("ada", "Ada Lovelace", "ada@example.com")
                    .with_avatar(Avatar::new("Ada Lovelace").with_image(photo.clone())),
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
        .push(
            Row::new()
                .push(
                    AvatarPair::new(
                        Avatar::new("Grace Hopper"),
                        Avatar::new("Ada Lovelace").with_image(photo),
                    )
                    .with_label("Survey team"),
                )
                .push(
                    Container::new(Text::new("Survey team").weight(FontWeight::Medium))
                        .with_padding(Insets {
                            top: theme.spacing.s1,
                            ..Insets::ZERO
                        }),
                ),
        )
        .push(Text::new("To").weight(FontWeight::Medium))
        .push(recipients.clone())
        .push(hint.clone())
        .push(
            Text::new("Choose a name to edit it. Use the cross to remove it.").tone(Tone::Neutral),
        );
    // Leave room for the keyboard ring inside the scrolling clip.
    let page = Container::new(page).with_padding(Insets::symmetric(
        theme.focus_offset + theme.focus_width,
        0.,
    ));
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
    let page = people(&theme);
    if let Some(i) = args.iter().position(|s| s == "--snapshot") {
        let path = args.get(i + 1).ok_or("Missing snapshot path")?;
        let mut host = HeadlessHost::new(page, theme, width, height, 2., compact);
        host.press_key(Key::Tab);
        host.press_key(Key::Tab);
        let issues = host.audit();
        assert!(issues.is_empty(), "{issues:#?}");
        return host
            .render_to_png(path)
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    run_window(WindowConfig::desktop("People", width, height, theme), page)
}
