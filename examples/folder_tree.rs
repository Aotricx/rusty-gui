//! Folder explorer. Click a disclosure arrow to expand or a row to open it.
use rusty_gui::{platform::headless::HeadlessHost, *};

/// A small mixed-media workspace for exploring the file tree.
pub fn sample() -> FileTree {
    let mut tree = FileTree::new(vec![
        FileNode::folder(
            "Projects",
            vec![
                FileNode::folder(
                    "Atlas",
                    vec![
                        FileNode::folder(
                            "Expedition",
                            vec![
                                FileNode::file("Field notes.md"),
                                FileNode::file("Northern pass.png"),
                                FileNode::file("Route samples.csv"),
                            ],
                        ),
                        FileNode::folder("Sources", vec![FileNode::file("map.rs")])
                            .with_expanded(true),
                        FileNode::file("Itinerary.pdf"),
                    ],
                ),
                FileNode::folder("Studio", vec![FileNode::file("Intro.mov")]),
            ],
        ),
        FileNode::folder(
            "Recordings",
            vec![FileNode::file("Forest.wav"), FileNode::file("Coast.mov")],
        )
        .with_expanded(true),
        FileNode::file("Archive.zip"),
    ])
    .with_explorer_style(true);
    tree.select_path("Projects/Atlas/Expedition/Field notes.md");
    tree
}
#[allow(dead_code)]
fn main() -> Result<(), String> {
    let mut theme = Theme::default_dark();
    let mut args = std::env::args().skip(1);
    let mut compact = false;
    let mut snapshot = None;
    let mut width = 320;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--compact" => compact = true,
            "--light" => theme = Theme::default_light(),
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot path")?),
            "--width" => {
                width = args
                    .next()
                    .ok_or("Missing width")?
                    .parse::<u32>()
                    .map_err(|e| e.to_string())?
            }
            _ => return Err(format!("Unknown argument {arg}")),
        }
    }
    let w = sample();
    let pad = theme.spacing.s3;
    let c = UiContext {
        theme: &theme,
        compact,
        focused: None,
        focus_visible: false,
        scale_factor: 2.,
    };
    let h = w
        .measure(
            Constraints::loose(Size::new(width as f32, f32::INFINITY)),
            &c,
        )
        .height;
    let height = (h + pad * 2.).ceil() as u32;
    if let Some(path) = snapshot {
        let mut host =
            HeadlessHost::new(w, theme, width, height, 2., compact).with_padding(Insets::all(pad));
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("Layout findings {findings:?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let mut config = WindowConfig::desktop("Folders", width, height, theme);
    config.compact = compact;
    run_window(config, w)
}
