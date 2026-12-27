use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

/// The same example can open a window, save one image, or audit and save
/// all four combinations in one pass with --variants and a snapshot path.
pub fn show<W: Widget + 'static>(
    title: &str,
    size: (u32, u32),
    build: impl Fn(&Theme, bool) -> W,
) -> Result<(), Box<dyn std::error::Error>> {
    let args = std::env::args().collect::<Vec<_>>();
    let flag = |s: &str| args.iter().any(|a| a == s);
    let path = args
        .iter()
        .position(|a| a == "--snapshot")
        .map(|i| args.get(i + 1).ok_or("Missing snapshot path"))
        .transpose()?;
    let variants = path.is_some() && flag("--variants");
    for light in [false, true] {
        for phone in [false, true] {
            if !variants && (light != flag("--light") || phone != flag("--compact")) {
                continue;
            }
            let theme = if light {
                Theme::default_light()
            } else {
                Theme::default_dark()
            };
            let (w, h) = if phone { (390, 680) } else { size };
            let widget = build(&theme, phone);
            if let Some(file) = path {
                let mut host =
                    HeadlessHost::new(widget, theme, w, h, 2., phone).with_padding(Insets::ZERO);
                host.dispatch(&Event::Wake);
                host.layout();
                host.step_tick(500.);
                let findings = host.audit();
                assert!(findings.is_empty(), "{findings:#?}");
                let mut file = std::path::PathBuf::from(file);
                if variants {
                    let mode = if light { "light" } else { "dark" };
                    let width = if phone { "phone" } else { "desktop" };
                    file.set_extension(format!("{mode}.{width}.png"));
                }
                host.render_to_png(file)?;
            } else {
                run_window(WindowConfig::desktop(title, w, h, theme), widget)?;
            }
        }
    }
    Ok(())
}
