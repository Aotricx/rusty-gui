use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

pub fn show<W: Widget + 'static>(
    title: &str,
    height: u32,
    make: impl Fn(&Theme) -> W,
) -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let flag = |s| args.iter().any(|a| a == s);
    let theme = if flag("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = flag("--phone");
    let width = if compact { 320 } else { 560 };
    let render = |theme: Theme, width, compact, path: &str| {
        let mut host = HeadlessHost::new(make(&theme), theme, width, height, 2., compact);
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("{findings:?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        Ok(())
    };
    if flag("--matrix") {
        for (name, theme) in [
            ("dark", Theme::default_dark()),
            ("light", Theme::default_light()),
        ] {
            for w in [320, 560] {
                render(
                    theme.clone(),
                    w,
                    w == 320,
                    &format!(
                        ".private/evidence/{}-{name}-{w}.png",
                        env!("CARGO_CRATE_NAME")
                    ),
                )?;
            }
        }
        Ok(())
    } else if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        render(
            theme,
            width,
            compact,
            args.get(i + 1).ok_or("Missing path")?,
        )
    } else {
        let widget = make(&theme);
        run_window(WindowConfig::desktop(title, width, height, theme), widget)
    }
}
