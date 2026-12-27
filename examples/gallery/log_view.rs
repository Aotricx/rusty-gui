//! Follow a stream, then inspect or request a copy of one full record.
use super::responsive;
use rusty_gui::{
    clipboard::{Clipboard, SystemClipboard},
    prelude::*,
};
fn entry(i: usize) -> (&'static str, &'static str, usize) {
    match i % 5 {
        0 => ("Info", "Preparing the index", 1),
        1 => ("Info", "Added the meeting notes", 1),
        2 => ("Warning", "Waiting for a connection", 3),
        3 => ("Info", "Connection restored", 1),
        _ => ("Complete", "Saved all changes", 1),
    }
}
pub(crate) fn main() -> Result<(), Box<dyn std::error::Error>> {
    responsive::show("Activity", (540, 504), |_, _| {
        let mut log = LogView::new();
        log.append((0..100_000).map(|i| {
            let (level, message, count) = entry(i);
            LogRecord::new(i.to_string(), format!("09:{:02}", i % 60), level, message)
                .with_repeat(count)
        }));
        let mut clipboard = SystemClipboard::new();
        WindowRoot::new(log).on_event(move |window, _| {
            if let Some(request) = window.child.take_action() {
                let key = match &request {
                    LogAction::Details(id) | LogAction::Copy(id) => id,
                };
                if let Ok(index) = key.parse() {
                    let (level, message, count) = entry(index);
                    let text = format!("09:{:02}   {level}   ×{count}\n{message}", index % 60);
                    let title = match request {
                        LogAction::Details(_) => "Record details",
                        LogAction::Copy(_) => {
                            if clipboard.write_text(&text).is_ok() {
                                return;
                            } else {
                                "Could not copy"
                            }
                        }
                    };
                    window.show("record", Dialog::new(title).with_body(text));
                }
            }
        })
    })
}
