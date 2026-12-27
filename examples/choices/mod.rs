//! Shared window and snapshot options for the choice examples.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

pub fn show<W: Widget + 'static>(
    name: &str,
    title: &str,
    size: (u32, u32),
    phone_height: u32,
    build: impl Fn() -> W,
    prepare: impl Fn(&mut HeadlessHost<W>),
) {
    let args: Vec<_> = std::env::args().collect();
    let flag = |s| args.iter().any(|a| a == s);
    let run = |light: bool, compact: bool, path: Option<&str>| {
        let theme = if light {
            Theme::default_light()
        } else {
            Theme::default_dark()
        };
        let (width, height) = if compact { (320, phone_height) } else { size };
        if let Some(path) = path {
            let mut host = HeadlessHost::new(build(), theme, width, height, 2., compact);
            host.layout();
            prepare(&mut host);
            assert!(host.audit().is_empty(), "{:?}", host.audit());
            if let Err(error) = host.render_to_png(path) {
                panic!("{error}")
            }
        } else if let Err(error) =
            run_window(WindowConfig::desktop(title, width, height, theme), build())
        {
            eprintln!("{error}")
        }
    };
    if flag("--matrix") {
        for (suffix, light, compact) in [
            ("dark", false, false),
            ("light", true, false),
            ("phone", false, true),
            ("phone-light", true, true),
        ] {
            run(
                light,
                compact,
                Some(&format!(".private/evidence/{name}-{suffix}.png")),
            );
        }
    } else {
        run(
            flag("--light"),
            flag("--compact"),
            args.windows(2)
                .find(|p| p[0] == "--snapshot")
                .map(|p| p[1].as_str()),
        );
    }
}
