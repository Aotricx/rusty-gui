//! Masked secret input (API keys, tokens).

use super::chat_kit::{Targets, part_action, state_fill, text_in, text_w};
use crate::accessibility::text_edit::{self, TextEdit};
use crate::clipboard::{Clipboard, SystemClipboard};
use crate::widgets::blink::Blink;
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    IconName, ImeEvent, Key, LayoutNode, MouseButton, OverlapPolicy, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon, widget::keyboard_action,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Field,
    Clear,
    Reveal,
}

/// Masked single-line secret field.
///
/// * The value is shown as bullets unless revealed with the **Show** toggle.
/// * Copy and cut are always swallowed, even while revealed; paste works (whitespace trimmed).
/// * The accessibility tree never contains the value: only "Empty" / "Secret entered".
/// * `Debug` redacts the value; the buffer is overwritten on [`Self::clear`] and drop
///   (best effort, since safe Rust cannot guarantee the allocator forgets it).
pub struct SecureInput {
    id: WidgetId,
    label: String,
    placeholder: String,
    value: String,
    revealed: bool,
    disabled: bool,
    hovered: bool,
    cur: Part,
    bounds: Rect,
    field: Rect,
    targets: Targets,
    kinds: Vec<Part>,
    blink: Blink,
    changed: bool,
    submitted: bool,
    clipboard: Box<dyn Clipboard>,
}

impl std::fmt::Debug for SecureInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SecureInput")
            .field("label", &self.label)
            .field("value", &"<redacted>")
            .field("revealed", &self.revealed)
            .finish()
    }
}

impl Drop for SecureInput {
    fn drop(&mut self) {
        wipe(&mut self.value);
    }
}

fn wipe(s: &mut String) {
    let mut bytes = std::mem::take(s).into_bytes();
    bytes.fill(0);
}

impl SecureInput {
    /// Creates an empty field with an accessible `label` (e.g. `"API key"`).
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            label: label.into(),
            placeholder: String::new(),
            value: String::new(),
            revealed: false,
            disabled: false,
            hovered: false,
            cur: Part::Field,
            bounds: Rect::ZERO,
            field: Rect::ZERO,
            targets: Targets::default(),
            kinds: Vec::new(),
            blink: Blink::default(),
            changed: false,
            submitted: false,
            clipboard: Box::new(SystemClipboard::new()),
        }
    }
    /// Sets the placeholder.
    #[must_use]
    pub fn with_placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = text.into();
        self
    }
    /// Replaces the clipboard used for paste.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Box::new(clipboard);
        self
    }
    /// Disables input.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// The secret. Callers decide what to do with it; it is never exposed to accessibility.
    #[must_use]
    pub fn value(&self) -> &str {
        &self.value
    }
    /// Replaces the secret programmatically (for example from a keychain) and hides it.
    pub fn set_value(&mut self, value: &str) {
        self.clear();
        self.insert(value);
    }
    /// Whether nothing has been entered.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }
    /// Whether the secret is currently visible.
    #[must_use]
    pub fn is_revealed(&self) -> bool {
        self.revealed
    }
    /// Shows or hides the secret.
    pub fn set_revealed(&mut self, revealed: bool) {
        self.revealed = revealed;
    }
    /// Erases the secret.
    pub fn clear(&mut self) {
        // The next secret starts hidden.
        self.revealed = false;
        if !self.value.is_empty() {
            wipe(&mut self.value);
            self.changed = true;
        }
    }
    /// Consumes the "value changed" flag.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Consumes the "Enter pressed" flag.
    pub fn take_submitted(&mut self) -> bool {
        std::mem::take(&mut self.submitted)
    }

    fn insert(&mut self, text: &str) {
        let before = self.value.len();
        self.value.extend(text.chars().filter(|c| !c.is_control()));
        self.changed |= self.value.len() != before;
        self.blink.restart();
    }
    /// Applies an edit from assistive technology. The field has no caret to move, and a
    /// selection would tell how long the secret is.
    fn accessible_edit(&mut self, edit: TextEdit) -> bool {
        self.cur = Part::Field;
        match edit {
            TextEdit::Select(_) => return false,
            TextEdit::Insert(text) => {
                let before = self.value.len();
                self.insert(&text);
                return text.is_empty() || self.value.len() != before;
            }
            TextEdit::Replace(text) => {
                self.clear();
                self.insert(&text);
            }
        }
        true
    }
    fn parts(&self) -> Vec<Part> {
        let mut v = Vec::new();
        if !self.value.is_empty() {
            v.push(Part::Clear);
        }
        v.push(Part::Reveal);
        v
    }
    fn reveal_label(&self) -> &'static str {
        if self.revealed { "Hide" } else { "Show" }
    }
    fn shown(&self) -> String {
        if self.revealed {
            self.value.clone()
        } else {
            "•".repeat(crate::text::segmentation::grapheme_count(&self.value))
        }
    }
    fn activate(&mut self, part: Part) {
        match part {
            Part::Clear => {
                self.clear();
                self.cur = Part::Field;
            }
            Part::Reveal => self.revealed = !self.revealed,
            Part::Field => {}
        }
    }
    fn text_area(&self, ctx: &UiContext<'_>) -> Rect {
        let r = self.bounds;
        let s = ctx.theme.spacing;
        let text_right = self.targets.rects.first().map_or(r.right(), |q| q.x);
        Rect::new(
            r.x + s.s3,
            r.y,
            (text_right - r.x - s.s3 - s.s1).max(0.),
            r.height,
        )
    }
}

impl Widget for SecureInput {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(ctx.theme.spacing.s8 * 10., ctx.control_height()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        self.bounds = r;
        self.field = r;
        let h = r.height;
        let kinds = self.parts();
        let mut rects = Vec::new();
        let mut x = r.right();
        for k in kinds.iter().rev() {
            let w = match k {
                Part::Reveal => (text_w("Show", t.type_scale.label, FontWeight::Medium)
                    .max(text_w("Hide", t.type_scale.label, FontWeight::Medium))
                    + 2. * s.s3)
                    .max(h),
                _ => h,
            };
            x -= w;
            rects.push(Rect::new(x, r.y, w, h));
            if ctx.compact {
                x -= s.touch_gap;
            }
        }
        rects.reverse();
        let enabled = vec![!self.disabled; rects.len()];
        self.kinds = kinds;
        self.targets.set(rects, enabled);
        let mut nodes = Vec::new();
        for (i, k) in self.kinds.iter().enumerate() {
            let (name, ctrl) = match k {
                Part::Clear => (
                    "Clear secret".to_string(),
                    Semantics::new(AccessRole::Button),
                ),
                _ => (
                    format!("{} {}", self.reveal_label(), self.label),
                    Semantics::new(AccessRole::Button).pressed(self.revealed),
                ),
            };
            let fill = state_fill(
                ctx,
                self.targets.hover == Some(i),
                self.targets.pressed == Some(i),
                false,
            );
            let bg = if fill.a == 0 { p.surface_sunken } else { fill };
            nodes.push(
                LayoutNode::new(
                    self.targets.ids[i],
                    name.clone(),
                    WidgetRole::Control,
                    self.targets.rects[i],
                )
                .with_semantics(ctrl.named(name).disabled(self.disabled))
                .with_interactive(!self.disabled)
                .with_contrast(p.text, bg, false),
            );
        }
        let status = if self.value.is_empty() {
            "Empty"
        } else {
            "Secret entered"
        };
        let text_right = self.targets.rects.first().map_or(r.right(), |q| q.x);
        let field_inner = Rect::new(r.x, r.y, (text_right - r.x).max(0.), h);
        let bg = if self.disabled {
            p.bg
        } else {
            p.surface_sunken
        };
        // The editable region is the control; the toggles are its children.
        LayoutNode::new(self.id, self.label.clone(), WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::TextBox)
                    .named(self.label.clone())
                    .described(format!("Protected field. {status}"))
                    .protected(true)
                    .disabled(self.disabled),
            )
            .with_interactive(!self.disabled)
            .with_contrast(
                if self.value.is_empty() {
                    p.muted
                } else {
                    p.text
                },
                bg,
                false,
            )
            .with_content_bounds(field_inner)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let r = self.bounds;
        let radii = CornerRadii::all(t.radii.md);
        let focused = ctx.is_focused(self.id);
        let (border, bw) = if self.disabled {
            (p.border_subtle, t.border_width())
        } else if focused && self.cur == Part::Field {
            (p.focus, t.input_border_width())
        } else {
            (p.field_border(self.hovered), t.border_width())
        };
        if ctx.is_focus_visible(self.id) && !self.disabled && self.cur == Part::Field {
            c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
        }
        c.fill_rounded_rect(
            r,
            radii,
            if self.disabled {
                p.bg
            } else {
                p.surface_sunken
            },
        );
        c.stroke_rounded_rect(r, radii, bw, border);
        let size = crate::widgets::copy_size(ctx);
        let area = self.text_area(ctx);
        if self.value.is_empty() {
            text_in(
                c,
                area,
                &self.placeholder,
                size,
                FontWeight::Regular,
                p.muted,
                false,
            );
        } else {
            let text = self.shown();
            let w = text_w(&text, size, FontWeight::Regular);
            let x = if w > area.width - s.s1 {
                area.right() - s.s1 - w
            } else {
                area.x
            };
            c.push_clip(area);
            let m = font::measure_text(&text, size, FontWeight::Regular);
            c.draw_text(
                &text,
                crate::Point::new(x, area.center().y - m.height * 0.5),
                size,
                FontWeight::Regular,
                if self.disabled { p.muted } else { p.text },
            );
            c.pop_clip();
        }
        if ctx.theme.motion.reduced || self.blink.shown() {
            if let Some(caret) = self.ime_cursor_rect(ctx) {
                c.fill_rect(caret, p.text);
            }
        }
        let inner = radii.inner(s.s0_5);
        for (i, k) in self.kinds.iter().enumerate() {
            let q = self.targets.rects[i];
            let fill = state_fill(
                ctx,
                self.targets.hover == Some(i),
                self.targets.pressed == Some(i),
                false,
            );
            if fill.a != 0 {
                c.fill_rounded_rect(q.inset(crate::Insets::all(s.s0_5)), inner, fill);
            }
            match k {
                Part::Clear => super::chat_kit::icon_in(c, q, IconName::Close, p.text, ctx),
                _ => text_in(
                    c,
                    q,
                    self.reveal_label(),
                    t.type_scale.label,
                    FontWeight::Medium,
                    p.text,
                    true,
                ),
            }
            if ctx.is_focus_visible(self.id) && self.cur == *k {
                c.draw_focus_ring(q, radii, t.focus_width, t.focus_offset, p.focus);
            }
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if !ctx.is_focused(self.id) || self.cur != Part::Field || self.disabled {
            return None;
        }
        crate::input::note_editor(self.id);
        crate::input::set_ime_secret();
        // Only publish the anchor. Never export a surrounding-text document,
        // even when Show is active. Blinking affects paint alone.
        let area = self.text_area(ctx);
        let size = crate::widgets::copy_size(ctx);
        let w = text_w(&self.shown(), size, FontWeight::Regular)
            .min((area.width - ctx.theme.spacing.s1).max(0.));
        let h = font::line_height(size);
        Rect::new(
            area.x + w,
            area.center().y - h * 0.5,
            ctx.theme.focus_width * 0.75,
            h,
        )
        .intersection(&area)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.disabled {
            return EventResponse::IGNORED;
        }
        let repaint = EventResponse::HANDLED_REPAINT;
        let focused = ctx.is_focused(self.id);
        match e {
            Event::PointerMove(pos) => {
                let (mut r, _) = self.targets.handle(e, self.id, ctx, true);
                let hovered = self.bounds.contains_half_open(*pos);
                r.needs_repaint |= hovered != self.hovered;
                self.hovered = hovered;
                if hovered && r.cursor.is_none() {
                    r.cursor = Some(CursorIcon::Text);
                }
                return r;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = self.targets.hit(*pos) {
                    self.cur = self.kinds[i];
                    let (r, _) = self.targets.handle(e, self.id, ctx, true);
                    return r;
                }
                if self.bounds.contains_half_open(*pos) {
                    self.cur = Part::Field;
                    self.blink.restart();
                    return EventResponse {
                        request_focus: true,
                        ..repaint
                    };
                }
                return EventResponse {
                    release_focus: focused,
                    needs_repaint: focused,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } => {
                let (r, act) = self.targets.handle(e, self.id, ctx, true);
                if let Some(i) = act {
                    let k = self.kinds[i];
                    self.activate(k);
                    return repaint;
                }
                return r;
            }
            Event::FocusLost => {
                self.revealed = false;
                self.targets.clear_focus();
                self.cur = Part::Field;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::Tick { dt_ms }
                if focused && self.cur == Part::Field && !ctx.theme.motion.reduced =>
            {
                return EventResponse {
                    needs_repaint: self.blink.advance(*dt_ms),
                    request_tick: true,
                    ..EventResponse::IGNORED
                };
            }
            _ => {}
        }
        if !focused {
            return EventResponse::IGNORED;
        }
        let edited = text_edit::receive(self.id, e, |edit| self.accessible_edit(edit));
        let request_tick = !ctx.theme.motion.reduced && self.cur == Part::Field;
        let mut out = match e {
            Event::TextInput(_) if edited.is_some() => match edited {
                Some(true) => repaint,
                _ => return EventResponse::IGNORED,
            },
            Event::TextInput(text) if self.cur == Part::Field => {
                self.insert(text);
                repaint
            }
            Event::Ime(ImeEvent::Commit { text, .. }) if self.cur == Part::Field => {
                self.insert(text);
                repaint
            }
            Event::KeyDown { key, modifiers, .. } => match key {
                Key::Tab => {
                    let order: Vec<Part> =
                        std::iter::once(Part::Field).chain(self.parts()).collect();
                    let pos = order.iter().position(|&k| k == self.cur).unwrap_or(0);
                    let next = if modifiers.shift {
                        pos.checked_sub(1)
                    } else {
                        Some(pos + 1).filter(|&n| n < order.len())
                    };
                    match next {
                        Some(n) => {
                            self.cur = order[n];
                            EventResponse {
                                request_focus: true,
                                ..repaint
                            }
                        }
                        None => {
                            self.cur = Part::Field;
                            return EventResponse::IGNORED;
                        }
                    }
                }
                Key::Enter | Key::Character(' ') if self.cur != Part::Field => {
                    let k = self.cur;
                    self.activate(k);
                    repaint
                }
                Key::Enter => {
                    self.submitted = true;
                    self.revealed = false;
                    repaint
                }
                Key::Backspace if self.cur == Part::Field => {
                    if modifiers.meta || modifiers.alt || modifiers.ctrl {
                        self.clear();
                    } else if !self.value.is_empty() {
                        let start = crate::text::prev_grapheme(&self.value, self.value.len());
                        self.value.truncate(start);
                        self.changed = true;
                    }
                    self.blink.restart();
                    repaint
                }
                Key::Character(ch) if modifiers.primary() => match ch.to_ascii_lowercase() {
                    // Copying or cutting a secret out of the field is never allowed.
                    'c' | 'x' => repaint,
                    'v' if self.cur == Part::Field => {
                        if let Ok(Some(text)) = self.clipboard.read_text() {
                            self.insert(text.trim());
                        }
                        repaint
                    }
                    _ => return EventResponse::IGNORED,
                },
                _ => return EventResponse::IGNORED,
            },
            _ => return EventResponse::IGNORED,
        };
        out.request_tick = request_tick;
        out
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = self.targets.index_of(target) {
            self.cur = self.kinds[i];
            let c = self.targets.rects[i].center();
            return part_action(self, c, action, ctx);
        }
        if self.disabled {
            return EventResponse::IGNORED;
        }
        keyboard_action(self, target, action, ctx)
    }
}
