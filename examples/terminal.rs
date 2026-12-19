//! Live Unix shell or a deterministic terminal transcript for snapshots.
use rusty_gui::font::{self, FontRole};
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

/// A full-screen application: alternate screen, box drawing, blocks, CJK, emoji and a status bar.
pub(crate) const TUI: &str = concat!(
    "\x1b[?1049h\x1b[2J\x1b[H",
    "\x1b[1;36m htop \x1b[0m \x1b[32m||||||||\x1b[0m\x1b[90m||||||\x1b[0m 57.1%   \x1b[2mTasks: 212, 1 running\x1b[0m\r\n",
    "┌──────────┬──────────────────────┬────────┐\r\n",
    "│\x1b[30;46m PID      \x1b[0m│\x1b[30;46m COMMAND              \x1b[0m│\x1b[30;46m CPU%   \x1b[0m│\r\n",
    "├──────────┼──────────────────────┼────────┤\r\n",
    "│ 4242     │ \x1b[1mcargo\x1b[0m test           │\x1b[31m 93.2   \x1b[0m│\r\n",
    "│ 4243     │ \x1b[3mrustc\x1b[0m                │\x1b[33m 41.0   \x1b[0m│\r\n",
    "│ 4244     │ 日本語 🙂 emoji      │\x1b[32m  0.3   \x1b[0m│\r\n",
    "╞══════════╧══════════════════════╧════════╡\r\n",
    "│ ░▒▓█ ▀▄ ▌▐ \x1b[4munderline\x1b[0m \x1b[9mstrike\x1b[0m \x1b[38;2;250;180;60mtruecolor\x1b[0m    │\r\n",
    "└──────────────────────────────────────────┘\r\n",
    "\x1b[24;1H\x1b[30;46mF1\x1b[0m\x1b[7mHelp \x1b[0m\x1b[38;5;208m F10 \x1b[0mQuit"
);

/// Pick a fixed-pitch family so every column lines up; the bundled default is proportional.
fn choose_mono_font() {
    for name in [
        "Menlo",
        "SF Mono",
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Consolas",
    ] {
        if font::set_family(FontRole::Mono, Some(name)).is_ok() {
            return;
        }
    }
}

fn main() -> Result<(), String> {
    choose_mono_font();
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|s| s == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let tui = args.iter().any(|s| s == "--tui");
    let (width, height) = (780, if tui { 540 } else { 444 });
    let mut term = Terminal::new();
    term.feed_bytes(if tui { TUI } else { SESSION }.as_bytes());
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
