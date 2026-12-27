//! Shows a PDF with search, selection, links and zoom. Without a file it shows a small guide to a
//! lagoon.
//!
//! `cargo run --example pdf_view -- [FILE] [--light] [--compact]`
//!
//! `--snapshot PATH` saves a picture instead of opening a window. With it, `--page N` shows a page,
//! `--find TEXT` what a search looks like, and `--locked` the question for a password.
#[path = "pdf_view/notes.rs"]
mod notes;
use rusty_gui::{
    Event, Theme, WindowConfig,
    files::PickedFile,
    pdf::PdfReader,
    platform::headless::HeadlessHost,
    widgets::{PdfView, PdfViewEvent},
};
use std::time::{Duration, Instant};

const SAMPLE: &[u8] = include_bytes!("pdf_view/lagoon.pdf");
const LOCKED: &[u8] = include_bytes!("../tests/fixtures/pdf/locked.pdf");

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
    let (mut compact, mut locked) = (false, false);
    let (mut snapshot, mut file, mut page, mut find) = (None, None, 1usize, None);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--light" => theme = Theme::default_light(),
            "--compact" => compact = true,
            "--locked" => locked = true,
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
        None => notes::annotated(SAMPLE),
    };
    let (width, height) = if compact { (390, 720) } else { (860, 720) };
    if let Some(path) = snapshot {
        let mut h = HeadlessHost::new(view, theme, width, height, 2., compact);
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
    rusty_gui::run_window(config, view)
}
