//! A keyed action strip in a live window or headless snapshot.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = args.iter().any(|a| a == "--compact");
    let strip = ActionStrip::new()
        .action("files", "Files", Some(IconName::Folder), true)
        .action("open", "Open", Some(IconName::File), false)
        .action("close", "Close", Some(IconName::Close), false);
    if let Some(path) = args.windows(2).find(|p| p[0] == "--snapshot") {
        let mut h = HeadlessHost::new(strip, theme, 410, 100, 2., compact);
        assert!(h.audit().is_empty());
        if let Err(e) = h.render_to_png(&path[1]) {
            panic!("{e}")
        }
    } else if let Err(e) = run_window(WindowConfig::desktop("Actions", 410, 100, theme), strip) {
        eprintln!("{e}")
    }
}
