//! One source file in reading, block and plain text modes.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

const NOTE: &str = "# Garden journal\n\n**June 18**   ·   Ada Lovelace\n\nThe first poppies opened this morning. Count the flowers before the afternoon rain.\n\n- [x] Label the seedlings\n- [ ] Collect seeds for next spring\n\n## Field observations\n\nBed | Flowers | Light\n--- | ---: | ---\nNorth | 18 | Shade\nSouth | 32 | Full sun\n\n> Leave the seed heads in place until they dry.";

fn page() -> WindowRoot<Column> {
    let choices = shared(
        SegmentedControl::new(vec![
            SegmentOption::new("read", "Read"),
            SegmentOption::new("edit", "Edit"),
            SegmentOption::new("raw", "Source"),
        ])
        .with_label("Note mode")
        .with_selected("edit"),
    );
    let mut note = LiveNote::new(SourceBlocks::parse(NOTE));
    note.activate_at(NOTE.find("first").unwrap_or_default());
    let note = shared(note);
    let tools = shared(
        ActionStrip::new()
            .action("bold", "Bold", None, false)
            .action("italic", "Italic", None, false)
            .action("strike", "Strike", None, false)
            .action("code", "Code", None, false),
    );
    let page = Column::new()
        .push(choices.clone())
        .push_sized(note.clone(), Sizing::fill())
        .push(tools.clone());
    WindowRoot::new(page).on_event(move |_, _| {
        if let Some(key) = tools.borrow_mut().take_action() {
            let style = match key.as_str() {
                "bold" => FormatStyle::Bold,
                "italic" => FormatStyle::Italic,
                "strike" => FormatStyle::Strike,
                _ => FormatStyle::Code,
            };
            note.borrow_mut().format(style);
        }
        if choices.borrow_mut().take_changed() {
            note.borrow_mut()
                .set_mode(match choices.borrow().selected() {
                    Some("read") => NoteMode::Reader,
                    Some("raw") => NoteMode::Raw,
                    _ => NoteMode::Live,
                });
        }
    })
}
fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let render = |file: Option<&str>, light, phone| {
        let theme = if light {
            Theme::default_light()
        } else {
            Theme::default_dark()
        };
        let width = if phone { 360 } else { 640 };
        let height = if phone { 810 } else { 620 };
        if let Some(path) = file {
            let mut host = HeadlessHost::new(page(), theme, width, height, 2., phone);
            assert!(host.audit().is_empty(), "{:?}", host.audit());
            host.render_to_png(path).map_err(|e| e.to_string())?;
            Ok(())
        } else {
            run_window(
                WindowConfig::desktop("Garden journal", width, height, theme),
                page(),
            )
        }
    };
    if args.iter().any(|a| a == "--proof") {
        for (name, light, phone) in [
            ("dark", false, false),
            ("light", true, false),
            ("phone", false, true),
            ("phone-light", true, true),
        ] {
            render(
                Some(&format!(".private/evidence/note-{name}.png")),
                light,
                phone,
            )?;
        }
        return Ok(());
    }
    render(
        args.windows(2)
            .find(|p| p[0] == "--snapshot")
            .map(|p| p[1].as_str()),
        args.iter().any(|a| a == "--light"),
        args.iter().any(|a| a == "--compact"),
    )
}
