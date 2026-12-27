//! One box for each character of a code that came by mail or from an app.
use super::{FieldFrame, danger_text};
use crate::clipboard::Clipboard;
use crate::widgets::TextBox;
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Key, LayoutNode, LivePoliteness, MouseButton, Point, Rect,
    Semantics, Size, TextKind, UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon,
    text::TextLayout, untrusted::display_text,
};

/// Asks for a one-time code, a character in every box.
///
/// Typing goes from box to box, a code from the clipboard fills them all, and spaces or dashes
/// in it do not matter. The last character makes the code complete, so nobody has to press a
/// button: ask [`Self::take_completed`]. Show that a code was wrong with [`Self::set_error`].
///
/// ```
/// use rusty_gui::CodeInput;
/// let mut code = CodeInput::new(6).with_groups_of(3).with_label("Code from your mail");
/// code.set_code("12 34-56");
/// assert_eq!(code.code(), "123456");
/// assert!(code.is_complete());
/// ```
pub struct CodeInput {
    id: WidgetId,
    bounds: Rect,
    /// Takes typing, the clipboard and input methods. It is never drawn.
    field: TextBox,
    cells: Vec<Option<char>>,
    boxes: Vec<Rect>,
    at: usize,
    groups: usize,
    letters: bool,
    masked: bool,
    disabled: bool,
    label: String,
    error: String,
    hovered: Option<usize>,
    completed: bool,
}
impl std::fmt::Debug for CodeInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodeInput")
            .field("length", &self.cells.len())
            .field("masked", &self.masked)
            .finish_non_exhaustive()
    }
}
impl CodeInput {
    /// Boxes for a code of `length` digits, one to twelve.
    #[must_use]
    pub fn new(length: usize) -> Self {
        let length = length.clamp(1, 12);
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            field: TextBox::new().with_frameless(true),
            cells: vec![None; length],
            boxes: vec![Rect::ZERO; length],
            at: 0,
            groups: 0,
            letters: false,
            masked: false,
            disabled: false,
            label: "Code".into(),
            error: String::new(),
            hovered: None,
            completed: false,
        }
    }
    /// Takes letters as well as digits, and writes them large.
    #[must_use]
    pub fn with_letters(mut self, letters: bool) -> Self {
        self.letters = letters;
        self
    }
    /// Leaves more room after every `size` boxes.
    #[must_use]
    pub fn with_groups_of(mut self, size: usize) -> Self {
        self.groups = size;
        self
    }
    /// Shows dots, for a code that nobody else should read.
    #[must_use]
    pub fn with_masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }
    /// What the code is, for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// Pastes from this clipboard instead of the one of the system.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.field = self.field.with_clipboard(clipboard);
        self
    }
    /// Ignores input, for example while the code is checked.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        self.hovered = None;
    }
    /// What has been typed so far, without the empty boxes.
    #[must_use]
    pub fn code(&self) -> String {
        self.cells.iter().flatten().collect()
    }
    /// Whether every box is filled.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.cells.iter().all(Option::is_some)
    }
    /// Fills the boxes from the first one on. Characters a code cannot have are left out.
    pub fn set_code(&mut self, code: &str) {
        self.cells.fill(None);
        self.at = 0;
        self.write(code);
        self.completed = false;
    }
    /// Empties every box, for the next try.
    pub fn clear(&mut self) {
        self.set_code("");
    }
    /// Says below the boxes what is wrong. Empty text, or the next character, takes it back.
    pub fn set_error(&mut self, error: impl Into<String>) {
        self.error = error.into();
    }
    /// The code, once each time the person completes it.
    pub fn take_completed(&mut self) -> Option<String> {
        std::mem::take(&mut self.completed).then(|| self.code())
    }
    /// Whether anything in `text` went into a box.
    fn write(&mut self, text: &str) -> bool {
        let letters = self.letters;
        let fits = |c: char| c.is_ascii_digit() || (letters && c.is_ascii_alphabetic());
        let all: Vec<char> = (text.chars())
            // Digits of other scripts mean the same.
            .map(|c| {
                c.to_digit(10)
                    .and_then(|d| char::from_digit(d, 10))
                    .unwrap_or(c)
            })
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| fits(*c))
            .collect();
        if all.is_empty() {
            return false;
        }
        // A whole code starts at the first box, wherever the cursor is.
        if all.len() >= self.cells.len() {
            self.at = 0;
        }
        for c in all {
            if self.at >= self.cells.len() {
                break;
            }
            self.cells[self.at] = Some(c);
            self.at += 1;
        }
        self.error.clear();
        self.completed = self.is_complete();
        true
    }
    /// The box that takes the next character.
    fn cursor(&self) -> usize {
        self.at.min(self.cells.len() - 1)
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: ctx.is_focused(self.id).then(|| self.field.id()),
            ..*ctx
        }
    }
    fn gaps(&self, ctx: &UiContext<'_>) -> (f32, f32) {
        let s = ctx.theme.spacing;
        let gap = if ctx.compact { s.s1_5 } else { s.s2 };
        (gap, s.s3)
    }
    /// How many wider gaps there are.
    fn breaks(&self) -> usize {
        (self.cells.len() - 1).checked_div(self.groups).unwrap_or(0)
    }
    fn cell(ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let high = ctx.control_height() + s.s3;
        Size::new(high - s.s1, high)
    }
    fn words(&self, width: f32, ctx: &UiContext<'_>) -> TextLayout {
        let size = ctx.theme.type_scale.label;
        TextLayout::wrapped(
            &display_text(&self.error),
            size,
            FontWeight::Medium,
            width.max(1.),
        )
    }
    /// The room below the boxes: for one line always, so that nothing jumps when an error comes,
    /// and for more when it is longer than the boxes are wide.
    fn error_h(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let lines = self.words(width, ctx).lines.len().max(1);
        t.spacing.s1_5 + lines as f32 * font::line_height(t.type_scale.label)
    }
}
impl Widget for CodeInput {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.field.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.field.tick_interval_ms()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let cell = Self::cell(ctx);
        let (gap, wide) = self.gaps(ctx);
        let n = self.cells.len() as f32;
        let w = n * cell.width + (n - 1.) * gap + self.breaks() as f32 * wide;
        let w = w.min(c.max_width).max(c.min_width);
        c.constrain(Size::new(w, cell.height + self.error_h(w, ctx)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let (gap, wide) = self.gaps(ctx);
        let cell = Self::cell(ctx);
        let n = self.cells.len() as f32;
        let gaps = (n - 1.) * gap + self.breaks() as f32 * wide;
        let w = ((r.width - gaps) / n).clamp(1., cell.width);
        let mut x = r.x;
        for (i, place) in self.boxes.iter_mut().enumerate() {
            if i > 0 {
                x += gap;
                if self.groups > 0 && i % self.groups == 0 {
                    x += wide;
                }
            }
            *place = Rect::new(x, r.y, w, cell.height);
            x += w;
        }
        self.field.set_disabled(self.disabled);
        let place = self.boxes[self.cursor()];
        self.field.layout(place, &self.child(ctx));
        let p = &ctx.theme.palette;
        let filled = self.cells.iter().flatten().count();
        let kind = if self.letters { "characters" } else { "digits" };
        let text = if self.masked {
            "\u{2022}".repeat(filled)
        } else {
            self.code()
        };
        let mut nodes = Vec::new();
        if !self.error.is_empty() {
            let row = Rect::new(
                r.x,
                r.y + Self::cell(ctx).height,
                r.width,
                self.error_h(r.width, ctx),
            );
            nodes.push(
                LayoutNode::new(self.id.derived(1), "CodeError", WidgetRole::Text, row)
                    .with_contrast(danger_text(ctx.theme), p.surface, false)
                    .with_semantics(
                        Semantics::new(AccessRole::Status)
                            .named(&self.error)
                            .live(LivePoliteness::Assertive),
                    ),
            );
        }
        LayoutNode::new(self.id, "CodeInput", WidgetRole::Control, r)
            .with_interactive(!self.disabled)
            .with_contrast(p.text, p.surface_sunken, false)
            .with_semantics(
                Semantics::new(AccessRole::TextBox)
                    .named(&self.label)
                    .described(format!("{filled} of {} {kind}", self.cells.len()))
                    .with_text_value(text)
                    .protected(self.masked)
                    .invalid(!self.error.is_empty())
                    .disabled(self.disabled)
                    .with_actions(&[AccessActionKind::Focus, AccessActionKind::SetValue]),
            )
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let focused = ctx.is_focused(self.id) && !self.disabled;
        let at = self.cursor();
        let size = t.type_scale.heading;
        let line = font::line_height(size);
        for (i, place) in self.boxes.iter().enumerate() {
            let here = focused && i == at;
            FieldFrame {
                // Only the box that takes the next character is the focused one.
                id: if here { self.id } else { WidgetId::from_raw(0) },
                hovered: self.hovered == Some(i),
                disabled: self.disabled,
                error: !self.error.is_empty() && !here,
            }
            .paint(c, *place, ctx);
            if self.groups > 0 && i > 0 && i % self.groups == 0 {
                let (gap, wide) = self.gaps(ctx);
                let x = place.x - (gap * 2. + wide) * 0.5 + gap * 0.5;
                let half = s.s1;
                let y = place.center().y;
                let (from, to) = (Point::new(x - half, y), Point::new(x + half, y));
                c.draw_line(from, to, t.focus_width, p.border_strong);
            }
            let center = place.center();
            if let Some(sign) = self.cells[i] {
                let ink = if self.disabled { p.muted } else { p.text };
                if self.masked {
                    c.fill_circle(center, s.s1 * 1.25, ink);
                } else {
                    let mut buffer = [0; 4];
                    let text = sign.encode_utf8(&mut buffer);
                    let weight = FontWeight::SemiBold;
                    let wide = font::measure_text(text, size, weight).width;
                    let from = Point::new(center.x - wide * 0.5, center.y - line * 0.5);
                    c.draw_text(text, from, size, weight, ink);
                    if here {
                        // The next character replaces this one.
                        let y = place.bottom() - s.s1_5;
                        let (from, to) = (center.x - s.s1_5, center.x + s.s1_5);
                        c.draw_line(Point::new(from, y), Point::new(to, y), 2., p.accent);
                    }
                }
            } else if here && self.field.is_caret_visible(&self.child(ctx)) {
                let high = line * 0.8;
                let bar = Rect::new(center.x - 0.75, center.y - high * 0.5, 1.5, high);
                c.fill_rounded_rect(bar, CornerRadii::all(0.75), p.text);
            }
        }
        if !self.error.is_empty() {
            let words = self.words(self.bounds.width, ctx);
            let mut at = Point::new(self.bounds.x, self.boxes[0].bottom() + t.spacing.s1_5);
            for i in 0..words.lines.len() {
                c.draw_text_line(&words, i, at, danger_text(t));
                at.y += font::line_height(words.font_size);
            }
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if !ctx.is_focused(self.id) || self.disabled {
            return None;
        }
        if self.masked {
            crate::input::set_ime_secret();
        } else if self.letters {
            crate::input::set_ime_kind(TextKind::Code);
        } else {
            crate::input::set_ime_kind(TextKind::OneTimeCode);
        }
        Some(self.boxes[self.cursor()])
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.disabled {
            return EventResponse::IGNORED;
        }
        if let (true, AccessAction::SetValueText(text)) = (target == self.id, action) {
            self.cells.fill(None);
            self.at = 0;
            self.write(text);
            return EventResponse::HANDLED_REPAINT;
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.disabled {
            return EventResponse::IGNORED;
        }
        let hit = |p: Point| self.boxes.iter().position(|r| r.contains_half_open(p));
        match e {
            Event::PointerMove(pos) => {
                let old = self.hovered;
                self.hovered = hit(*pos);
                return EventResponse {
                    needs_repaint: old != self.hovered,
                    cursor: self.hovered.map(|_| CursorIcon::Text),
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if !self.bounds.contains_half_open(*pos) {
                    let focused = ctx.is_focused(self.id);
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                }
                // Behind the last character there is nothing to choose.
                let next = self.cells.iter().position(Option::is_none);
                let next = next.unwrap_or(self.cells.len() - 1);
                self.at = hit(*pos).map_or(next, |i| i.min(next));
                return EventResponse {
                    request_focus: true,
                    request_tick: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerUp { .. } | Event::MultiClick { .. } => return EventResponse::IGNORED,
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                let at = self.cursor();
                let moved = match key {
                    Key::ArrowLeft => Some(at.saturating_sub(1)),
                    Key::ArrowRight => Some(at + 1),
                    Key::Home => Some(0),
                    Key::End => Some(self.cells.len()),
                    Key::Delete => {
                        self.cells[at] = None;
                        Some(at)
                    }
                    Key::Backspace if modifiers.meta || modifiers.alt || modifiers.ctrl => {
                        self.cells.fill(None);
                        Some(0)
                    }
                    Key::Backspace => {
                        // The box itself first, then the ones before it.
                        let at = if self.at < self.cells.len() && self.cells[at].is_some() {
                            at
                        } else if self.at >= self.cells.len() {
                            self.cells.len() - 1
                        } else {
                            at.saturating_sub(1)
                        };
                        self.cells[at] = None;
                        Some(at)
                    }
                    _ => None,
                };
                if let Some(at) = moved {
                    let end =
                        (self.cells.iter().position(Option::is_none)).unwrap_or(self.cells.len());
                    self.at = at.min(end.max(self.at.min(at)));
                    self.error.clear();
                    return EventResponse {
                        request_tick: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
            _ => {}
        }
        // Everything else is text in one of its many ways, or the blinking of the cursor.
        let child = self.child(ctx);
        let mut r = self.field.handle_event(e, &child);
        r.request_focus = false;
        if !self.field.value().is_empty() && self.field.composition().is_none() {
            let text = self.field.value().to_owned();
            self.field.set_value("");
            self.write(&text);
            r.needs_repaint = true;
            r.handled = true;
        }
        r
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "windows")))]
#[test]
fn a_masked_code_keeps_its_digits_out_of_the_desktop_input_method() {
    use crate::platform::headless::HeadlessHost;

    for masked in [true, false] {
        let code = CodeInput::new(6).with_masked(masked);
        let mut h = HeadlessHost::new(code, crate::Theme::default_dark(), 390, 120, 2., false);
        h.focused = Some(h.widget.id());
        h.type_text("123456");
        let caret = crate::input::query_caret(|| h.widget.ime_cursor_rect(&h.context()));
        assert_eq!(caret.map(|(_, secret)| secret), Some(masked));
        assert_eq!(h.widget.take_completed().as_deref(), Some("123456"));
        let first = format!("{:?}", h.widget);
        h.widget.set_code("654321");
        assert_eq!(first, format!("{:?}", h.widget));
    }
}
