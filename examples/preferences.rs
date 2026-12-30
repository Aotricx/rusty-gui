//! Validate a profile before applying a theme. Run with --light or --compact.
use rusty_gui::{BUILTIN_PRESETS, ThemeSelection, platform::headless::HeadlessHost, prelude::*};

/// Builds the window with the requested initial appearance.
pub fn page(dark: bool) -> WindowRoot<Scrollable<Column>> {
    let name = shared(TextBox::new().with_placeholder("Ada Lovelace"));
    let presets = shared(PickList::new(BUILTIN_PRESETS.iter().map(|p| p.name)));
    presets.borrow_mut().set_selected(0);
    let night = shared(Switch::new("").with_checked(dark));
    let apply = shared(Button::new("Apply").with_variant(ButtonVariant::Primary));
    let status = shared(Text::new("Confirm to change the window."));
    let page = Column::new()
        .push(PageHeader::new("Profile"))
        .push(FormRow::new("Display name", name.clone()))
        .push(SectionTitle::new("Appearance"))
        .push(FormRow::new("Palette", presets.clone()))
        .push(FormRow::new("Dark mode", night.clone()))
        .push(status.clone())
        .push(apply.clone());

    WindowRoot::scrolling(page)
        .with_theme(Theme::dark_if(dark))
        .on_event(move |screen, _| {
            // Consume both actions even when the first one is true.
            if apply.borrow_mut().was_clicked() | name.borrow_mut().was_submitted() {
                let empty = name.borrow().value().trim().is_empty();
                name.borrow_mut().set_error(empty);
                if empty {
                    status.borrow_mut().set_text("Enter a display name.");
                    screen.focus(name.borrow().id());
                } else {
                    status.borrow_mut().set_text("Ready to apply.");
                    screen.show(
                        "apply",
                        Dialog::new("Apply this profile?")
                            .with_description("Change the name and colors in this window.")
                            .with_actions("Cancel", "Confirm"),
                    );
                }
            }
            // Keep the draft in the controls until the person confirms.
            if screen.take_answer("apply") == Some(DialogResult::Confirmed) {
                let choice = ThemeSelection {
                    preset_index: presets.borrow().selected().unwrap_or_default(),
                    mode: ThemeMode::dark_if(night.borrow().is_checked()),
                    ..ThemeSelection::default()
                };
                screen.set_theme(choice.build_theme());
                status
                    .borrow_mut()
                    .set_text(format!("Applied for {}", name.borrow().value().trim()));
            }
        })
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let dark = !args.iter().any(|a| a == "--light");
    let compact = args.iter().any(|a| a == "--compact");
    let (width, height) = if compact { (390, 720) } else { (640, 560) };
    let theme = Theme::dark_if(dark);
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let file = args.get(i + 1).ok_or("--snapshot needs a file name")?;
        let mut host = HeadlessHost::new(page(dark), theme, width, height, 2., compact);
        host.render_to_png(file).map_err(|e| e.to_string())?;
        return Ok(());
    }
    run_window(
        WindowConfig::desktop("Profile", width, height, theme),
        page(dark),
    )
}
