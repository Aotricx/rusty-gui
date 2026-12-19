//! A live keyboard and input method monitor with deterministic 2× snapshots.
use rusty_gui::{
    input::{CursorIcon, set_ime_document},
    platform::headless::HeadlessHost,
    *,
};
use std::ops::Range;

pub(crate) struct Monitor {
    field: TextBox,
    bounds: Rect,
    key: String,
    preedit: Option<String>,
    replacement: Option<Range<usize>>,
}
impl Monitor {
    pub(crate) fn new() -> Self {
        Self {
            field: TextBox::new()
                .with_label("Typing area")
                .with_placeholder("Type here"),
            bounds: Rect::ZERO,
            key: "Waiting for input".into(),
            preedit: None,
            replacement: None,
        }
    }
    fn selection(&self) -> Range<usize> {
        if let Some((a, b)) = self.field.selection() {
            return a.min(b)..a.max(b);
        }
        let caret = self
            .field
            .value()
            .char_indices()
            .nth(self.field.caret())
            .map_or(self.field.value().len(), |(i, _)| i);
        caret..caret
    }
}
impl Widget for Monitor {
    fn id(&self) -> WidgetId {
        self.field.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext) -> Size {
        c.constrain(Size::new(
            ctx.theme.spacing.s8 * 14.,
            ctx.control_height() * 7.,
        ))
    }
    fn layout(&mut self, b: Rect, ctx: &UiContext) -> LayoutNode {
        self.bounds = b;
        let s = ctx.theme.spacing;
        let field = Rect::new(b.x, b.y + s.s8 * 2. + s.s2, b.width, ctx.control_height());
        self.field.layout(field, ctx)
    }
    fn paint(&self, canvas: &mut Canvas, ctx: &UiContext) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let b = self.bounds;
        let font = t.type_scale;
        let focused = ctx.is_focused(self.id());
        canvas.push_clip(b.inflate(t.focus_width + t.focus_offset));
        canvas.draw_text(
            "Native input",
            Point::new(b.x, b.y),
            font.heading,
            FontWeight::SemiBold,
            p.text,
        );
        canvas.draw_text(
            "Try an Option character or compose text with an input method.",
            Point::new(b.x, b.y + s.s8),
            font.copy,
            FontWeight::Regular,
            p.muted,
        );
        self.field.paint(canvas, ctx);
        let top = self.field.bounds().bottom() + s.s6;
        let row = t.control_heights.md;
        let panel = Rect::new(b.x, top, b.width, row * 3. + s.s4);
        canvas.fill_rounded_rect(panel, CornerRadii::all(t.radii.lg), p.surface);
        let rows = [
            ("Focus", if focused { "Typing area" } else { "Inactive" }),
            ("Last key", self.key.as_str()),
            ("Composition", self.preedit.as_deref().unwrap_or("Idle")),
        ];
        for (i, (label, value)) in rows.iter().enumerate() {
            let center = top + s.s2 + row * (i as f32 + 0.5);
            let left = b.x + s.s4;
            let start = left + s.s8 * 4.;
            let y = center - font::measure_text(label, font.copy, FontWeight::Medium).height * 0.5;
            canvas.draw_text(
                label,
                Point::new(left, y),
                font.copy,
                FontWeight::Medium,
                p.muted,
            );
            canvas.push_clip(Rect::new(
                start,
                center - row * 0.5,
                (b.right() - start - s.s4).max(0.),
                row,
            ));
            canvas.draw_text(
                value,
                Point::new(start, y),
                font.copy,
                FontWeight::Regular,
                if i == 0 && focused {
                    p.accent_ink
                } else {
                    p.text
                },
            );
            canvas.pop_clip();
        }
        canvas.pop_clip();
    }
    fn ime_cursor_rect(&self, ctx: &UiContext) -> Option<Rect> {
        if !ctx.is_focused(self.id()) {
            return None;
        }
        set_ime_document(self.field.value(), self.selection());
        let r = self.field.text_rect();
        let size = if ctx.compact {
            ctx.theme.type_scale.copy_lg
        } else {
            ctx.theme.type_scale.copy
        };
        let x = font::char_x_offset(
            self.field.value(),
            self.field.caret(),
            size,
            FontWeight::Regular,
        ) - self.field.scroll_x();
        Some(Rect::new(
            (r.x + x).min(r.right()).max(r.x),
            r.y,
            ctx.theme.focus_width,
            r.height,
        ))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext) -> EventResponse {
        let mut response = EventResponse::IGNORED;
        match e {
            Event::KeyDown { key, .. } | Event::KeyUp { key, .. } => {
                let phase = if matches!(e, Event::KeyDown { .. }) {
                    "Down"
                } else {
                    "Up"
                };
                self.key = format!("{phase}    {key:?}");
                response.needs_repaint = true;
                if matches!(e, Event::KeyDown { key: Key::Tab, .. }) {
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
            Event::Ime(event) if ctx.is_focused(self.id()) => {
                match event {
                    ImeEvent::Start => self.preedit = Some(String::new()),
                    ImeEvent::Preedit {
                        text, replacement, ..
                    } => {
                        self.preedit = Some(text.clone());
                        if replacement.is_some() {
                            self.replacement.clone_from(replacement);
                        }
                    }
                    ImeEvent::Commit { text, replacement } => {
                        self.preedit = None;
                        let range = replacement.clone().or(self.replacement.take());
                        if let Some(range) = range {
                            let mut value = self.field.value().to_owned();
                            if value.get(range.clone()).is_some() {
                                let caret =
                                    value[..range.start].chars().count() + text.chars().count();
                                value.replace_range(range, text);
                                self.field.set_value(value);
                                self.field.set_caret(caret);
                            }
                        } else {
                            self.field
                                .handle_event(&Event::TextInput(text.clone()), ctx);
                        }
                    }
                    ImeEvent::Cancel | ImeEvent::End => {
                        self.preedit = None;
                        self.replacement = None;
                    }
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost => {
                self.preedit = None;
                self.replacement = None;
            }
            Event::PointerMove(p) if self.field.bounds().contains(*p) => {
                response.cursor = Some(CursorIcon::Text)
            }
            _ => {}
        }
        response.merge(self.field.handle_event(e, ctx))
    }
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|s| s == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let (width, height) = (496, 312);
    if let Some(i) = args.iter().position(|s| s == "--snapshot") {
        let path = args.get(i + 1).ok_or("Expected a PNG path")?;
        for compact in [true, false] {
            let mut host =
                HeadlessHost::new(Monitor::new(), theme.clone(), width, height, 2., compact);
            host.focused = Some(host.widget.id());
            let findings = host.audit();
            if !findings.is_empty() {
                return Err(format!("{findings:?}"));
            }
            if !compact {
                let key = Key::Character('o');
                let modifiers = Modifiers {
                    alt: true,
                    ..Default::default()
                };
                host.dispatch(&Event::KeyDown {
                    keypad: false,
                    key,
                    modifiers,
                });
                host.dispatch(&Event::TextInput("Smørrebrød".into()));
                host.dispatch(&Event::KeyUp { key, modifiers });
                host.render_to_png(path).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    } else {
        run_window(
            WindowConfig::desktop("Native input", width, height, theme),
            Monitor::new(),
        )
    }
}
