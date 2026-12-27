//! A field journal with 100,000 entries. Use --compact for a phone viewport.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn journal(theme: &Theme) -> WidgetList<usize> {
    let s = theme.spacing;
    let scale = theme.type_scale;
    let entries = [
        (
            "Ada Lovelace",
            "The tide is out. We can reach the east pools on foot this morning.",
        ),
        (
            "Mary Anning",
            "I marked the safest path on the map. Please take a second sample from the deep pool below the steps.",
        ),
        ("Charles Darwin", "Three new shells in the first tray."),
        (
            "Ada Lovelace",
            "I added the water temperature beside each sample. The readings are almost identical across the two sites, even in the shade.",
        ),
        ("Mary Anning", "The sketches are ready for review."),
        (
            "Charles Darwin",
            "The west path is clear again. Meet at the pier after lunch?",
        ),
    ];
    let mut list = WidgetList::new(0..100_000, move |i: &usize| {
        let (name, body) = entries[i % entries.len()];
        let heading = RichText::new([
            TextSpan::new(name).weight(FontWeight::SemiBold),
            TextSpan::new(format!("     {}:{:02}", 9 + (i % 60) / 30, (i % 30) * 2))
                .tone(Tone::Neutral),
        ]);
        let note = Column::new()
            .with_gap(s.s1)
            .push(heading)
            .push(Text::new(body).with_font_size(scale.copy_lg))
            .push(Rule::horizontal());
        Container::new(note).with_padding(Insets::symmetric(s.s1, s.s2))
    })
    .with_label("Field journal")
    .with_reading_position(ReadingPosition::open(Some(99_984)));
    list.arrived(99_997..100_000);
    list
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let flag = |s: &str| args.iter().any(|a| a == s);
    let theme = if flag("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = flag("--compact");
    let (width, height) = if compact { (320, 640) } else { (640, 540) };
    let screen = WindowRoot::new(journal(&theme));
    if let Some(path) = args.windows(2).find(|a| a[0] == "--snapshot") {
        let mut host = HeadlessHost::new(screen, theme, width, height, 2., compact);
        let findings = host.audit();
        assert!(findings.is_empty(), "{findings:?}");
        host.render_to_png(&path[1])?;
    } else {
        run_window(
            WindowConfig::desktop("Field journal", width, height, theme),
            screen,
        )?;
    }
    Ok(())
}
