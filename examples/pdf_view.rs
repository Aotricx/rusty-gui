//! Shows a PDF with search, selection, links and zoom. Without a file it shows a small guide to a
//! lagoon.
//!
//! `cargo run --example pdf_view -- [FILE] [--light] [--compact]`
//!
//! `--snapshot PATH` saves a picture instead of opening a window. With it, `--page N` shows a page,
//! `--find TEXT` what a search looks like, and `--locked` the question for a password.
//! Try `--page 3 --notes` for grouped notes or `--retry` for an interrupted text read.
#[path = "pdf_view/notes.rs"]
mod notes;
use rusty_gui::{
    Event, Theme, WindowConfig,
    files::PickedFile,
    pdf::{PageIssue, PageOperation, PdfAsk, PdfNews, PdfReader, PdfSource},
    platform::headless::HeadlessHost,
    widgets::{PdfView, PdfViewEvent},
};
use std::time::{Duration, Instant};

const SAMPLE: &[u8] = include_bytes!("pdf_view/lagoon.pdf");
const LOCKED: &[u8] = include_bytes!("../tests/fixtures/pdf/locked.pdf");

/// The sample stays readable when the text of its first sheet is interrupted.
struct Interrupted(PdfReader, bool, Option<PageIssue>);
impl PdfSource for Interrupted {
    fn ask(&mut self, ask: PdfAsk) {
        if !self.1 && matches!(ask, PdfAsk::Read(0)) {
            self.1 = true;
            self.2 = Some(PageIssue::new(0, PageOperation::Read, "Text unavailable"));
        } else {
            self.0.ask(ask);
        }
    }
    fn news(&mut self) -> Option<PdfNews> {
        self.0.news()
    }
    fn take_page_issue(&mut self) -> Option<PageIssue> {
        self.2.take().or_else(|| self.0.take_page_issue())
    }
}

/// Lets the reader work until the view does not wait for anything.
fn settle(h: &mut HeadlessHost<PdfView>) -> Result<(), String> {
    let start = Instant::now();
    while h.is_tick_armed() {
        if start.elapsed() > Duration::from_secs(20) {
            return Err("The document is not ready after 20 seconds".into());
        }
        std::thread::sleep(Duration::from_millis(4));
        h.dispatch(&Event::Tick { dt_ms: 100. });
        h.layout();
    }
    Ok(())
}

fn main() -> Result<(), String> {
    let mut theme = Theme::default_dark();
    let (mut retry, mut notes) = (false, false);
    let (mut compact, mut locked) = (false, false);
    let (mut snapshot, mut file, mut page, mut find) = (None, None, 1usize, None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--light" => theme = Theme::default_light(),
            "--compact" => compact = true,
            "--locked" => locked = true,
            "--retry" => retry = true,
            "--notes" => notes = true,
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot path")?),
            "--find" => find = Some(args.next().ok_or("Missing text")?),
            "--page" => {
                let number = args.next().and_then(|n| n.parse().ok());
                page = number.ok_or("Missing page number")?;
            }
            _ if arg.starts_with("--") => return Err(format!("Unknown argument {arg}")),
            _ => file = Some(arg),
        }
    }
    let view = match &file {
        Some(path) => {
            let file = PickedFile::from_path(path).map_err(|e| format!("{path}: {e}"))?;
            PdfView::open(&file)
        }
        None if locked => PdfView::new(PdfReader::from_bytes(LOCKED.to_vec())),
        None if retry => PdfView::new(Interrupted(
            PdfReader::from_bytes(SAMPLE.to_vec()),
            false,
            None,
        )),
        None => notes::annotated(SAMPLE),
    };
    let (width, height) = if compact { (390, 720) } else { (860, 720) };
    if let Some(path) = snapshot {
        let mut h = HeadlessHost::new(view, theme, width, height, 2., compact);
        if compact {
            h.padding = rusty_gui::Insets::ZERO;
        }
        h.layout();
        settle(&mut h)?;
        h.widget.go_to(page.max(1) - 1, None);
        if let Some(what) = find {
            h.widget.find(&what);
        }
        h.dispatch(&Event::Tick { dt_ms: 100. });
        h.layout();
        settle(&mut h)?;
        while let Some(event) = h.widget.take_event() {
            if let PdfViewEvent::Failed(why) = event {
                return Err(why);
            }
        }
        if notes {
            h.click_on("2 notes")?;
            h.layout();
        }
        let findings = h.audit();
        if !findings.is_empty() {
            return Err(format!("PDF view audit {findings:#?}"));
        }
        h.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let name = file.as_deref().unwrap_or("A Day at the Lagoon");
    let mut config = WindowConfig::desktop(name, width, height, theme);
    config.compact = compact;
    let handle = rusty_gui::platform::WindowHandle::new();
    config = config.with_handle(handle.clone());
    let screen = rusty_gui::WindowRoot::new(view)
        .with_margin(0.)
        .on_event(move |screen, _| {
            while let Some((key, _)) = screen.child.take_mark_action() {
                handle.set_title(match key {
                    0 => "Field guide",
                    2 => "Check the tide table",
                    _ => "Add a diagram",
                });
            }
        });
    rusty_gui::run_window(config, screen)
}
