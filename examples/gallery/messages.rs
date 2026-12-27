//! Conversation controls shared by the gallery and the standalone example.
use rusty_gui::prelude::*;

#[allow(clippy::type_complexity)]
pub const SAMPLES: &[(&str, fn() -> Box<dyn Widget>)] = &[
    ("attachment-tray", attachments),
    ("message-bubble", bubbles),
    ("operation-row", operations),
    ("reaction-strip", reactions),
    ("symbol-grid", symbols),
];

fn bubbles() -> Box<dyn Widget> {
    let inbound =
        |text| MessageBubble::new(BubbleSide::Incoming, Text::new(text)).with_width_cap(0.8);
    Box::new(
        Column::new()
            .push(
                inbound("I’ve marked the quiet paths on the map.")
                    .with_header(Text::new("Ada Lovelace").weight(FontWeight::SemiBold))
                    .with_group(BubbleGroup::First),
            )
            .push(inbound("Shall we meet at the east gate?").with_group(BubbleGroup::Last))
            .push(
                MessageBubble::new(
                    BubbleSide::Outgoing,
                    Text::new("Yes, see you there at ten."),
                )
                .with_width_cap(0.8)
                .with_footer(Text::new("Read at 9:41").with_scale(0.9)),
            ),
    )
}

// The examples only change their local fixtures. They never read or write files.
struct Demo<W, F>(W, F);
impl<W: Widget, F: FnMut(&mut W) -> bool> Widget for Demo<W, F> {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.0.measure(l, c)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.0.layout(r, c)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.0.paint(canvas, c)
    }
    fn wants_tick(&self) -> bool {
        self.0.wants_tick()
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.0.ime_cursor_rect(c)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let mut r = self.0.handle_event(e, c);
        r.needs_repaint |= (self.1)(&mut self.0);
        r
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &rusty_gui::AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let mut r = self.0.handle_accessibility_action(id, a, c);
        r.needs_repaint |= (self.1)(&mut self.0);
        r
    }
}

fn attachments() -> Box<dyn Widget> {
    use AttachmentAction::*;
    let mut files = vec![
        AttachmentItem::new("map", "Footpaths.pdf")
            .with_size(81260)
            .with_actions([Preview, Save]),
        AttachmentItem::new("notes", "Field notes.txt")
            .with_size(680)
            .with_actions([Preview, Reveal, Remove]),
        AttachmentItem::new("photo", "East gate.jpg")
            .with_pending(true)
            .with_actions([Preview, Remove]),
    ];
    let tray = shared(AttachmentTray::new(files.clone()));
    let note = shared(Text::new("Choose a file to preview it."));
    let page = Column::new().push(tray.clone()).push(note.clone());
    Box::new(Demo(page, move |_: &mut Column| {
        let mut tray = tray.borrow_mut();
        let Some(action) = tray.take_event() else {
            return false;
        };
        let status = match action {
            AttachmentEvent::Preview(id) if id == "map" => {
                "Map preview · The east gate is by the lake."
            }
            AttachmentEvent::Preview(_) => "Notes preview · Meet at the gate at ten.",
            AttachmentEvent::Remove(id) => {
                files.retain(|f| f.id() != id);
                tray.set_items(files.clone());
                "Detached from draft"
            }
            AttachmentEvent::Save(_) => "Save requested",
            AttachmentEvent::Reveal(_) => "Show in folder requested",
        };
        note.borrow_mut().set_text(status);
        true
    }))
}

fn symbols() -> Box<dyn Widget> {
    let items = [
        ("★", "Star"),
        ("♥", "Heart"),
        ("☀", "Sun"),
        ("☂", "Umbrella"),
        ("☕", "Coffee"),
        ("✎", "Pencil"),
        ("♫", "Music"),
        ("⚑", "Flag"),
        ("✓", "Check"),
        ("✉", "Envelope"),
        ("→", "Right"),
        ("↗", "North east"),
    ];
    let grid =
        shared(SymbolGrid::new(items.map(|(glyph, name)| {
            SymbolItem::new(name, glyph, name, "Signs")
        })));
    let result = shared(Text::new("Pick a symbol"));
    let page = Column::new().push(grid.clone()).push(result.clone());
    Box::new(Demo(page, move |_: &mut Column| {
        let Some(name) = grid.borrow_mut().take_picked() else {
            return false;
        };
        result.borrow_mut().set_text(format!("Picked {name}"));
        true
    }))
}

fn reactions() -> Box<dyn Widget> {
    let strip = ReactionStrip::new([
        ReactionItem::new("love", "♥", 3, true)
            .with_name("Love")
            .with_participants(["Ada Lovelace", "Grace Hopper", "You"]),
        ReactionItem::new("yes", "✓", 2, false)
            .with_name("Agreed")
            .with_participants(["Ada Lovelace", "Grace Hopper"]),
        ReactionItem::new("star", "★", 1, false)
            .with_name("Star")
            .with_participants(["Grace Hopper"]),
        ReactionItem::new("sun", "☀", 1, false)
            .with_name("Sunny")
            .with_participants(["Ada Lovelace"]),
    ]);
    Box::new(Demo(strip, |s: &mut ReactionStrip| {
        s.take_toggle().is_some()
    }))
}

fn operations() -> Box<dyn Widget> {
    let mut upload = OperationRow::new("upload", "Sending field notes");
    upload.set_state(OperationState::Working);
    upload.set_progress(7, Some(10));
    upload.set_actions([("cancel", "Cancel")]);
    let mut sync = OperationRow::new("sync", "Updating maps");
    sync.set_state(OperationState::Paused);
    sync.set_progress(2, Some(4));
    sync.set_detail("Connection lost. Your changes are saved on this device.");
    sync.set_actions([("retry", "Try again"), ("later", "Later")]);
    let upload = shared(upload);
    let sync = shared(sync);
    let page = Column::new().push(upload.clone()).push(sync.clone());
    Box::new(Demo(page, move |_: &mut Column| {
        for row in [&upload, &sync] {
            let mut row = row.borrow_mut();
            if let Some((_, key)) = row.take_action() {
                row.set_pending(false);
                if key == "retry" {
                    row.set_state(OperationState::Complete);
                    row.set_progress(4, Some(4));
                    row.set_detail("Maps are up to date.");
                } else {
                    row.set_state(OperationState::Paused);
                    row.set_detail(if key == "later" {
                        "Update postponed."
                    } else {
                        "Transfer stopped."
                    });
                }
                row.set_actions([] as [(&str, &str); 0]);
                return true;
            }
        }
        false
    }))
}
