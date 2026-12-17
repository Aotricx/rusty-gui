//! Live Unix shell or a deterministic terminal transcript for snapshots.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::widgets::terminal::Terminal;
use rusty_gui::{Theme, Widget, WindowConfig, run_window};

pub(crate) const SESSION: &str = concat!(
    "\x1b]2;workspace / atlas\x07",
    "\x1b[1;36m~/atlas\x1b[0m  \x1b[35mmain\x1b[0m  $ cargo test --lib\r\n",
    "   \x1b[1;32mCompiling\x1b[0m atlas \x1b[2mv0.8.0\x1b[0m\r\n",
    "    \x1b[32mFinished\x1b[0m test profile \x1b[2min 0.42s\x1b[0m\r\n\r\n",
    "running 3 tests\r\n",
    "test layout::wrap_lines       ... \x1b[32mok\x1b[0m\r\n",
    "test layout::align_columns    ... \x1b[32mok\x1b[0m\r\n",
    "test render::compose_frame    ... \x1b[32mok\x1b[0m\r\n\r\n",
    "test result: \x1b[1;32mok\x1b[0m. 3 passed, 0 failed\r\n\r\n",
    "\x1b[1;36m~/atlas\x1b[0m  \x1b[35mmain\x1b[0m  $ atlas build --show-config\r\n",
    "  \x1b[38;2;193;125;246mlet\x1b[0m target = \x1b[38;2;61;190;146m\"desktop\"\x1b[0m;\r\n",
    "  \x1b[38;2;193;125;246mlet\x1b[0m scale  = \x1b[38;5;214m2.0\x1b[0m;\r\n\r\n",
    "  \x1b[1;34mBuild\x1b[0m  [\x1b[36m========================\x1b[0m]  100%  \x1b[2m24/24 assets\x1b[0m\r\n",
    "  \x1b[32mReady\x1b[0m  \x1b[4mdist/atlas\x1b[0m  \x1b[2m(1.8 MB)\x1b[0m\r\n\r\n",
    "\x1b[1;36m~/atlas\x1b[0m  \x1b[35mmain\x1b[0m  $ "
);

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|s| s == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (width, height) = (780, 444);
    let mut term = Terminal::new();
    term.feed_bytes(SESSION.as_bytes());
    if let Some(i) = args.iter().position(|s| s == "--snapshot") {
        let path = args.get(i + 1).ok_or("missing snapshot path")?;
        let mut host = HeadlessHost::new(term, theme, width, height, 2., false);
        host.focused = Some(host.widget.id());
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("{findings:#?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(unix)]
    let term = {
        use rusty_gui::terminal::PosixPty;
        // Keep the transcript separate from the actual shell prompt.
        term.feed_bytes(b"\r\n");
        term.with_pty(PosixPty::spawn("/bin/sh", &["-i"], 80, 24).map_err(|e| e.to_string())?)
    };
    #[cfg(not(unix))]
    let term = term.with_pty(rusty_gui::terminal::MemoryPty::default());
    run_window(
        WindowConfig::desktop("Terminal", width, height, theme),
        term,
    )
}
