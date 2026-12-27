//! Host-resolved pictures on one scrolling Markdown page.
use rusty_gui::{
    platform::headless::HeadlessHost, prelude::*, scene::ImageData, theme_presets::data_color,
};
use std::sync::Arc;

// Original sample pixels. A real host supplies decoded content from its file store.
fn hills(theme: &Theme) -> Arc<ImageData> {
    let sky = theme.palette.surface_sunken;
    let colors = [
        data_color(theme, 1),
        data_color(theme, 2),
        data_color(theme, 3),
    ];
    let mut pixels = Vec::new();
    for y in 0..200 {
        for x in 0..800 {
            let (u, v) = (x as f32 / 800., y as f32 / 200.);
            let mut ink = sky.mix(colors[0], (1. - v) * 0.35);
            if ((u - 0.72) * 4.).hypot(v - 0.32) < 0.17 {
                ink = colors[1];
            }
            for (i, color) in colors.iter().enumerate() {
                let layer = i as f32;
                let ridge = 0.50
                    + layer * 0.16
                    + (u * 8. + layer * 2.).sin() * 0.11
                    + (u * 14. + layer).cos() * 0.06;
                if v > ridge {
                    ink = color.mix(theme.palette.surface, 0.44 - layer * 0.18);
                }
            }
            pixels.extend_from_slice(&[ink.r, ink.g, ink.b, ink.a]);
        }
    }
    Arc::new(ImageData::new(800, 200, pixels).unwrap_or_else(|| ImageData::from_solid(1, 1, sky)))
}

fn page(theme: &Theme) -> WindowRoot<Column> {
    let pixels = hills(theme);
    let mut source = String::from("# Walking routes\n");
    let mut images = Vec::new();
    for (i, alt) in [
        "Sunrise over the ridge",
        "Bridge at the ford",
        "The lower trail",
        "Meadow in bloom",
    ]
    .iter()
    .enumerate()
    {
        source.push('\n');
        let start = source.len();
        source.push_str(&format!("![{alt}](route-{i}.png)\n"));
        let mut image = PictureBlock::new(format!("view-{i}"), alt);
        let state = match i {
            0 => ImageState::Ready(pixels.clone()),
            1 => ImageState::Retryable,
            2 => ImageState::Loading,
            _ => ImageState::Unavailable,
        };
        image.set_state(image.token(), state);
        images.push((start, image));
    }
    let mut note = LiveNote::new(SourceBlocks::parse(source));
    note.set_mode(NoteMode::Reader);
    for (start, image) in images {
        note.attach_picture(start, image);
    }
    let note = shared(note);
    let status = shared(Text::new("Select a picture action."));
    WindowRoot::new(
        Column::new()
            .push_sized(note.clone(), Sizing::fill())
            .push(status.clone()),
    )
    .on_event(move |_, _| {
        let mut note = note.borrow_mut();
        if let Some(action) = note.take_picture_action() {
            status.borrow_mut().set_text(match action {
                PictureAction::Retry(token) => {
                    note.set_picture_state(token, ImageState::Unavailable);
                    "Retry failed. The original is unavailable."
                }
                PictureAction::Copy(_) => "Copy requested",
                PictureAction::Open(_) => "Open requested",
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
        let width = if phone { 360 } else { 560 };
        let height = 810;
        let page = page(&theme);
        if let Some(path) = file {
            let mut host = HeadlessHost::new(page, theme, width, height, 2., phone);
            assert!(host.audit().is_empty(), "{:?}", host.audit());
            host.render_to_png(path).map_err(|e| e.to_string())?;
            Ok(())
        } else {
            run_window(
                WindowConfig::desktop("Walking routes", width, height, theme),
                page,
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
                Some(&format!(".private/evidence/picture-{name}.png")),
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
