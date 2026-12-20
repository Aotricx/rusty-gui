//! A virtualized file grid. Pass --list, --compact, --light or --snapshot PATH.
use rusty_gui::{platform::headless::HeadlessHost, scene::ImageData, theme_presets::data_color, *};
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

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut theme = Theme::default_dark();
    let mut compact = false;
    let mut layout = FileLayout::Grid;
    let mut snapshot = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--compact" => compact = true,
            "--list" => layout = FileLayout::List,
            "--light" => theme = Theme::default_light(),
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot file")?),
            _ => return Err(format!("Unknown option {arg}")),
        }
    }
    let items = [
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
            landscape(&theme)
        } else {
            None
        },
    })
    .collect();
    let mut view = FileCollection::new(items).with_tab_entry(true);
    view.set_layout(layout);
    view.select(Some(1));
    let (width, height) = match (layout, compact) {
        (FileLayout::Grid, false) => (690, 290),
        (FileLayout::Grid, true) => (320, 544),
        (FileLayout::List, false) => (660, 508),
        (FileLayout::List, true) => (320, 576),
    };
    if let Some(path) = snapshot {
        let pad = theme.spacing.s3;
        let mut h = HeadlessHost::new(view, theme, width, height, 2., compact)
            .with_padding(Insets::all(pad));
        let issues = h.audit();
        if !issues.is_empty() {
            return Err(format!("{issues:#?}"));
        }
        h.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let mut config = WindowConfig::desktop("Files", width, height, theme);
    config.compact = compact;
    run_window(config, view)
}
