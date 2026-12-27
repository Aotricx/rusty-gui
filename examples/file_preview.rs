//! File preview with optional --image, --actual, --code, --text or --unknown specimens.
use rusty_gui::{image::ImageData, markdown::Language, platform::headless::HeadlessHost, *};
use std::sync::Arc;

/// A small Markdown field report.
pub fn sample() -> FilePreview {
    FilePreview::new(
        "Field notes.md",
        "2 KB  ·  Today, 9:42 AM",
        FileContent::Markdown(
            "# North ridge\n\nThe east trail catches the first light. The lake remains in shadow until late morning.\n\n## Before departure\n\n- [x] Pack the spare batteries\n- [ ] Download the trail map\n- [ ] Check the weather\n\n> Follow the white trail markers after the bridge."
                .into(),
        ),
    )
}

// A small print with distinct landmarks for testing focal points while zooming.
fn print(theme: &Theme) -> Result<FilePreview, String> {
    let (width, height) = (960, 600);
    let mut pixels = Vec::with_capacity(width * height * 4);
    let [sky, haze, light, far, near] = [0, 3, 4, 2, 1].map(|i| data_color(theme, i));
    for row in 0..height {
        let y = row as f32 / height as f32;
        let band = sky.mix(haze, y);
        for col in 0..width {
            let x = col as f32 / width as f32;
            let ridge = 0.57 - 0.15 * (6. * x + 1.).sin() - 0.03 * (20. * x).sin();
            let foreground = 0.75 - 0.13 * (5. * x - 1.75).sin();
            let color = if y > foreground {
                near.mix(theme.palette.surface, y - foreground)
            } else if y > ridge {
                far.mix(haze, y - ridge)
            } else if ((x - 0.66) * 1.6).hypot(y - 0.36) < 0.16 {
                light.mix(theme.palette.surface, 0.3)
            } else {
                band
            };
            pixels.extend([color.r, color.g, color.b, 255]);
        }
    }
    let data = ImageData::new(width as u32, height as u32, pixels).ok_or("Invalid print")?;
    Ok(FilePreview::new(
        "First light.png",
        "380 KB  ·  Yesterday, 7:50 AM",
        FileContent::Image(Arc::new(data)),
    ))
}

#[allow(dead_code)]
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut theme = Theme::default_dark();
    let mut compact = false;
    let mut snapshot = None;
    let mut kind = String::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--compact" => compact = true,
            "--light" => theme = Theme::default_light(),
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot path")?),
            "--image" | "--actual" | "--text" | "--code" | "--unknown" => kind = arg,
            _ => return Err(format!("Unknown argument {arg}")),
        }
    }
    let mut view=match kind.as_str(){
        "--image"|"--actual"=>print(&theme)?.with_image_steps([0.5,1.,1.5,2.,4.,8.]),
        "--text"=>FilePreview::new("North ridge route and departure checklist.txt","1 KB  ·  Today",FileContent::Text("Start at the east trailhead.\n\nTake the marked path north until the second bridge. Turn west to follow the stream.\n\n".repeat(5))),
        "--code"=>FilePreview::new("file_preview.rs","Rust source",FileContent::Code(Language::Rust,include_str!("file_preview.rs").into())),
        "--unknown"=>FilePreview::new("Originals.zip","4 MB  ·  Monday",FileContent::Unknown),
        _=>sample(),
    }.with_tab_entry(true);
    if kind == "--actual" {
        view.set_image_mode(ImageMode::ActualPixels);
    }
    let (width, height) = if compact { (320, 490) } else { (640, 480) };
    if let Some(path) = snapshot {
        let mut h = HeadlessHost::new(view, theme, width, height, 2., compact);
        let findings = h.audit();
        if !findings.is_empty() {
            return Err(format!("File preview audit {findings:#?}"));
        }
        h.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let mut cfg = WindowConfig::desktop("File preview", width, height, theme);
    cfg.compact = compact;
    run_window(cfg, view)
}
