//! Multiline chat composer with attachments, tool slots, a counter and Send/Stop.

use super::chat_kit::{Targets, gap, icon_in, state_fill, text_in, text_w};
use super::file_tree::short_name;
use crate::clipboard::Clipboard;
use crate::widgets::{CompletionEditor, CompletionIntent};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    IconName, Insets, Key, LayoutNode, OverlapPolicy, Rect, Semantics, Size, TextEditor, UiContext,
    Widget, WidgetId, WidgetRole, font, input::CursorIcon, untrusted::display_text,
    widget::pointer_action,
};
use std::ops::Range;

/// Content handed over when the user submits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    /// The message text (not trimmed of interior whitespace).
    pub text: String,
    /// Names of the attachments that were staged.
    pub attachments: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Grip,
    Editor,
    Remove(usize),
    Slot(usize),
    Send,
}

fn has_overlay(n: &LayoutNode) -> bool {
    (n.role == WidgetRole::Overlay && n.bounds.width > 0. && n.bounds.height > 0.)
        || n.children.iter().any(has_overlay)
}
fn focusable(n: &LayoutNode) -> bool {
    n.interactive || n.children.iter().any(focusable)
}

/// Multiline composer.
///
/// * Enter submits, Shift+Enter inserts a newline; Enter during IME composition commits the
///   composition instead of submitting.
/// * The editor grows with its content up to [`Self::with_max_lines`], then scrolls.
/// * The submit button becomes **Stop** while [`Self::set_generating`] is `true`.
/// * Tab moves between the editor, attachment remove buttons, slots and the submit button.
pub struct PromptInput {
    id: WidgetId,
    editor: TextEditor,
    attachments: Vec<String>,
    slots: Vec<Box<dyn Widget>>,
    slot_rects: Vec<Rect>,
    slot_focusable: Vec<bool>,
    slot_overlay: Vec<bool>,
    generating: bool,
    disabled: bool,
    limit: Option<usize>,
    min_lines: usize,
    max_lines: usize,
    resizing: bool,
    fixed: Option<f32>,
    height_change: Option<Option<f32>>,
    grip: Rect,
    drag: Option<(f32, f32, Option<f32>)>,
    available: Option<f32>,
    ceiling: f32,
    submitted: Option<Submission>,
    stop_requested: bool,
    targets: Targets,
    cur: Item,
    captured: Option<Item>,
    bounds: Rect,
    editor_rect: Rect,
    counter_rect: Rect,
    chip_rects: Vec<Rect>,
    height: f32,
}

impl std::fmt::Debug for PromptInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PromptInput")
            .field("generating", &self.generating)
            .field("attachments", &self.attachments)
            .finish()
    }
}

impl Default for PromptInput {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptInput {
    /// Creates an empty composer.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            editor: TextEditor::new()
                .with_placeholder("Message")
                .with_label("Prompt"),
            attachments: Vec::new(),
            slots: Vec::new(),
            slot_rects: Vec::new(),
            slot_focusable: Vec::new(),
            slot_overlay: Vec::new(),
            generating: false,
            disabled: false,
            limit: None,
            min_lines: 1,
            max_lines: 8,
            resizing: false,
            fixed: None,
            height_change: None,
            grip: Rect::ZERO,
            drag: None,
            available: None,
            ceiling: 0.,
            submitted: None,
            stop_requested: false,
            targets: Targets::default(),
            cur: Item::Editor,
            captured: None,
            bounds: Rect::ZERO,
            editor_rect: Rect::ZERO,
            counter_rect: Rect::ZERO,
            chip_rects: Vec::new(),
            height: 0.,
        }
    }
    /// Sets the placeholder text.
    #[must_use]
    pub fn with_placeholder(mut self, text: impl Into<String>) -> Self {
        let e = std::mem::take(&mut self.editor);
        self.editor = e.with_placeholder(text);
        self
    }
    /// Sets the editor's accessible name (default "Prompt"). It must say what the field is
    /// for; a placeholder alone is not a name.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        let e = std::mem::take(&mut self.editor);
        self.editor = e.with_label(label);
        self
    }
    /// Replaces the system clipboard used by the editor.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        let e = std::mem::take(&mut self.editor);
        self.editor = e.with_clipboard(clipboard);
        self
    }
    /// Sets the initial text.
    #[must_use]
    pub fn with_value(mut self, text: impl Into<String>) -> Self {
        self.set_value(text);
        self
    }
    /// Sets the number of lines the editor may grow to before scrolling.
    #[must_use]
    pub fn with_max_lines(mut self, lines: usize) -> Self {
        self.max_lines = lines.max(1);
        self
    }
    /// Minimum visible lines in growing mode, bounded by the configured maximum.
    #[must_use]
    pub fn with_min_lines(mut self, lines: usize) -> Self {
        self.min_lines = lines.max(1);
        self
    }
    /// Adds a desktop handle above the draft. Compact layouts always grow automatically.
    #[must_use]
    pub fn with_resizing(mut self, enabled: bool) -> Self {
        self.resizing = enabled;
        self
    }
    /// Restores a fixed editor height in logical pixels, excluding attachments and tools.
    /// Pass None to follow the draft again. Compact mode leaves this preference intact.
    pub fn set_height_override(&mut self, height: Option<f32>) {
        self.drag = None;
        self.fixed = height.filter(|h| h.is_finite());
    }
    /// Takes a finished resize, or Some(None) when the user restored automatic sizing.
    pub fn take_height_change(&mut self) -> Option<Option<f32>> {
        self.height_change.take()
    }
    /// Enables the character counter and blocks submission beyond `chars`.
    #[must_use]
    pub fn with_limit(mut self, chars: usize) -> Self {
        self.limit = Some(chars);
        self
    }
    /// Adds a widget (a tool toggle, an attach button, ...) to the toolbar row.
    #[must_use]
    pub fn with_tool(mut self, widget: impl Widget + 'static) -> Self {
        self.slots.push(Box::new(widget));
        self
    }
    /// Adds a model selector (or any widget) after the tools in the toolbar row.
    #[must_use]
    pub fn with_model_selector(self, widget: impl Widget + 'static) -> Self {
        self.with_tool(widget)
    }
    /// Starts with staged attachments.
    #[must_use]
    pub fn with_attachments(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.retire_targets_from(0);
        self.attachments = names.into_iter().map(Into::into).collect();
        self
    }
    /// Disables the whole composer.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.set_disabled(disabled);
        self
    }
    /// Enables or disables the composer.
    pub fn set_disabled(&mut self, disabled: bool) {
        if disabled {
            self.cancel_drag();
        }
        self.disabled = disabled;
        self.editor.set_disabled(disabled);
    }
    /// Switches the submit button to Stop while a response is being generated.
    pub fn set_generating(&mut self, generating: bool) {
        if self.generating != generating {
            self.retire_targets_from(self.attachments.len());
            self.generating = generating;
        }
    }
    /// Whether the Stop button is showing.
    #[must_use]
    pub fn is_generating(&self) -> bool {
        self.generating
    }
    /// Stages an attachment chip.
    pub fn add_attachment(&mut self, name: impl Into<String>) {
        self.retire_targets_from(self.attachments.len());
        self.attachments.push(name.into());
    }
    /// Staged attachment names.
    #[must_use]
    pub fn attachments(&self) -> &[String] {
        &self.attachments
    }
    /// The current draft text.
    #[must_use]
    pub fn value(&self) -> &str {
        self.editor.value()
    }
    /// The field of the message, to read its caret and selection.
    #[must_use]
    pub fn editor(&self) -> &TextEditor {
        &self.editor
    }
    /// Puts text where the caret stands, in place of a selection, as one step to undo.
    pub fn insert(&mut self, text: &str) {
        self.editor
            .replace_completion(self.editor.selected_range(), text);
        self.cur = Item::Editor;
    }
    /// Replaces the draft text.
    pub fn set_value(&mut self, text: impl Into<String>) {
        self.editor.set_value(text);
        self.editor.set_caret(self.editor.value().len());
    }
    /// Takes the pending submission.
    pub fn take_submitted(&mut self) -> Option<Submission> {
        self.submitted.take()
    }
    /// Takes and clears the pending stop request.
    pub fn take_stop_requested(&mut self) -> bool {
        std::mem::take(&mut self.stop_requested)
    }
    /// Id of the inner editor (focus it for keyboard entry).
    #[must_use]
    pub fn editor_id(&self) -> WidgetId {
        self.editor.id()
    }
    /// Whether the draft exceeds the configured limit.
    #[must_use]
    pub fn is_over_limit(&self) -> bool {
        self.limit
            .is_some_and(|l| self.editor.value().chars().count() > l)
    }
    /// Whether the current draft may be sent.
    #[must_use]
    pub fn can_send(&self) -> bool {
        !self.disabled
            && !self.generating
            && !self.editor.value().trim().is_empty()
            && !self.is_over_limit()
    }

    fn side(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height()
    }
    fn send_name(&self) -> &'static str {
        if self.generating {
            "Stop generating"
        } else {
            "Send message"
        }
    }
    fn send_enabled(&self) -> bool {
        !self.disabled && (self.generating || self.can_send())
    }
    fn counter_text(&self) -> Option<String> {
        self.limit
            .map(|l| format!("{} / {l}", self.editor.value().chars().count()))
    }
    fn order(&self) -> Vec<Item> {
        let mut v = vec![Item::Editor];
        if !self.grip.is_empty() && !self.disabled {
            v.push(Item::Grip);
        }
        v.extend((0..self.attachments.len()).map(Item::Remove));
        v.extend(
            (0..self.slots.len())
                .filter(|&j| self.slot_focusable.get(j).copied().unwrap_or(true))
                .map(Item::Slot),
        );
        v.push(Item::Send);
        v
    }
    // Remove buttons precede Send/Stop. Never reuse a retired button's
    // assistive identity or a press in progress for a different action.
    fn retire_targets_from(&mut self, index: usize) {
        self.targets.ids.truncate(index);
        self.targets.pressed = self.targets.pressed.filter(|&i| i < index);
        self.targets.hover = self.targets.hover.filter(|&i| i < index);
    }
    fn submit(&mut self) -> bool {
        if !self.can_send() {
            return false;
        }
        self.retire_targets_from(0);
        self.submitted = Some(Submission {
            text: self.editor.value().to_string(),
            attachments: std::mem::take(&mut self.attachments),
        });
        self.editor.set_value("");
        self.cur = Item::Editor;
        true
    }
    fn activate(&mut self, item: Item) {
        match item {
            Item::Send => {
                if self.generating {
                    self.stop_requested = true;
                } else {
                    self.submit();
                }
            }
            Item::Remove(i) if i < self.attachments.len() => {
                self.retire_targets_from(i);
                self.attachments.remove(i);
                self.cur = Item::Editor;
            }
            _ => {}
        }
    }
    fn item_ctx<'a>(&self, ctx: &UiContext<'a>, item: Item) -> UiContext<'a> {
        let focused = ctx.is_focused(self.id) && self.cur == item;
        let id = match item {
            Item::Editor => Some(self.editor.id()),
            Item::Slot(j) => self.slots.get(j).map(|s| s.id()),
            _ => None,
        };
        UiContext {
            focused: if focused { id } else { None },
            ..*ctx
        }
    }
    fn target_of(&self, item: Item) -> Option<usize> {
        match item {
            Item::Remove(i) => Some(i),
            Item::Send => Some(self.attachments.len()),
            _ => None,
        }
    }
    fn item_of_target(&self, t: usize) -> Item {
        if t < self.attachments.len() {
            Item::Remove(t)
        } else {
            Item::Send
        }
    }
    fn grip_height(&self, ctx: &UiContext<'_>) -> f32 {
        if self.resizing && !ctx.compact {
            ctx.theme.control_heights.xs
        } else {
            0.
        }
    }
    fn minimum(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height() + ctx.theme.spacing.s2
    }
    fn editor_height(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        let pad = if ctx.compact {
            t.spacing.s2
        } else {
            t.spacing.s1_5
        } * 2.;
        let line = font::line_height(crate::widgets::copy_size(ctx));
        if !ctx.compact {
            if let Some(h) = self.fixed {
                return h.max(Self::minimum(ctx));
            }
        }
        let min = (self.min_lines.min(self.max_lines) as f32 * line + pad).max(Self::side(ctx));
        let max = (self.max_lines as f32 * line + pad).max(min);
        (self.editor.height_at_width(width, ctx) + pad).clamp(min, max)
    }
    fn chips_height(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let (_, h) = self.flow_chips(Rect::new(0., 0., width, 0.), ctx);
        h
    }
    fn chip_width(&self, name: &str, max: f32, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let w = s.s2
            + s.s4
            + s.s1
            + text_w(name, ctx.theme.type_scale.label, FontWeight::Medium)
            + s.s1
            + Self::side(ctx);
        // Without a rest, as rounding would leave the name a hair too little room and shorten it.
        (w.ceil() + s.s0_5).min(max)
    }
    fn flow_chips(&self, area: Rect, ctx: &UiContext<'_>) -> (Vec<Rect>, f32) {
        let side = Self::side(ctx);
        let g = gap(ctx);
        let mut rects = Vec::new();
        let (mut x, mut y) = (area.x, area.y);
        for name in &self.attachments {
            let w = self.chip_width(name, area.width, ctx);
            if x > area.x && x + w > area.right() {
                x = area.x;
                y += side + g;
            }
            rects.push(Rect::new(x, y, w, side));
            x += w + g;
        }
        let h = if rects.is_empty() {
            0.
        } else {
            y + side - area.y
        };
        (rects, h)
    }
    fn slot_row_height(ctx: &UiContext<'_>) -> f32 {
        Self::side(ctx)
    }
    /// Whether the button stands beside the text, as on a phone, where nothing else needs the row
    /// below it.
    fn beside(&self, ctx: &UiContext<'_>) -> bool {
        ctx.compact && self.slots.is_empty() && self.limit.is_none()
    }
    fn editor_width(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        if self.beside(ctx) {
            (width - Self::side(ctx) - gap(ctx)).max(0.)
        } else {
            width
        }
    }
    fn total(&self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let (s2, side) = (ctx.theme.spacing.s2, Self::slot_row_height(ctx));
        let chips = self.chips_height(width, ctx);
        let top = self.grip_height(ctx) + if chips > 0. { chips + s2 } else { 0. };
        let text = self.editor_height(self.editor_width(width, ctx), ctx);
        if self.beside(ctx) {
            top + text.max(side)
        } else {
            top + text + s2 + side
        }
    }

    /// Height required at `width` for the current draft, chips and toolbar.
    pub fn fit(&mut self, width: f32, ctx: &UiContext<'_>) -> f32 {
        self.fit_within(width, f32::INFINITY, ctx)
    }
    /// Measures a bottom-anchored composer. Give it the height remaining after reserving
    /// space for other content, so dragging can enlarge even a tightly allocated editor.
    pub fn fit_within(&mut self, width: f32, available: f32, ctx: &UiContext<'_>) -> f32 {
        self.available = available.is_finite().then_some(available.max(0.));
        // Reflow the editor at its final width so its content height is current.
        let probe = Rect::new(0., 0., self.editor_width(width, ctx), Self::side(ctx));
        self.editor.layout(probe, ctx);
        self.height = self.total(width, ctx).min(available.max(0.));
        self.height
    }
}

impl Widget for PromptInput {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let width = if c.max_width.is_finite() && c.max_width < f32::MAX {
            c.max_width
        } else {
            s.s8 * 14.
        };
        c.constrain(Size::new(width, self.total(width, ctx)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let side = Self::side(ctx);
        let g = gap(ctx);
        let mut nodes = Vec::new();
        let tools = if self.beside(ctx) { 0. } else { side + s.s2 };
        // In a bottom-aligned column the allocated height follows the draft.
        // A drag may borrow room above it, keeping five spacing units for the page.
        let available = self.available.take().unwrap_or_else(|| {
            crate::overlay::window_viewport().map_or(r.height, |window| {
                (r.bottom() - window.y - s.s8 * 5.).max(r.height)
            })
        });
        let mut gh = self.grip_height(ctx);
        let (mut chips, ch) = self.flow_chips(Rect::new(r.x, r.y, r.width, 0.), ctx);
        let top = if ch > 0. { ch + s.s2 } else { 0. };
        // Omit the handle when it would leave no usable adjustment range.
        if available <= tools + top + gh + Self::minimum(ctx) {
            gh = 0.;
        }
        self.grip = Rect::new(r.x, r.y, r.width, gh);
        if gh == 0. {
            self.cancel_drag();
            if self.cur == Item::Grip {
                self.cur = Item::Editor;
            }
        } else {
            for chip in &mut chips {
                chip.y += gh;
            }
        }
        let mut y = r.y + gh + top;
        let mut rects: Vec<Rect> = Vec::new();
        let mut enabled: Vec<bool> = Vec::new();
        for (i, rect) in chips.iter().enumerate() {
            let remove = Rect::new(rect.right() - side, rect.y, side, side);
            rects.push(remove);
            enabled.push(!self.disabled);
            let _ = i;
        }
        self.chip_rects = chips;
        let chrome = top + gh + tools;
        let room = (r.height - chrome).max(0.);
        self.ceiling = (available - chrome).max(Self::minimum(ctx));
        let ew = self.editor_width(r.width, ctx);
        let eh = self.editor_height(ew, ctx).min(room);
        let er = Rect::new(r.x, y, ew, eh);
        let enode = self.editor.layout(er, &self.item_ctx(ctx, Item::Editor));
        if gh > 0. {
            let step = font::line_height(crate::widgets::copy_size(ctx));
            let name = "Resize prompt";
            let semantics = Semantics::new(AccessRole::Slider)
                .named(name)
                .described("Use arrows to resize. Enter or double-click resets.")
                .disabled(self.disabled)
                .with_range(
                    eh.into(),
                    Self::minimum(ctx).min(eh).into(),
                    self.ceiling.into(),
                    step.into(),
                );
            nodes.push(
                LayoutNode::new(self.grip_id(), name, WidgetRole::Control, self.grip)
                    .with_interactive(!self.disabled)
                    .with_semantics(semantics),
            );
        }
        self.editor_rect = er;
        y = if self.beside(ctx) {
            er.bottom().max(y + side) - side
        } else {
            er.bottom() + s.s2
        };
        // Toolbar row.
        let row_h = Self::slot_row_height(ctx);
        let send = Rect::new(r.right() - side, y, side, side);
        let mut counter = Rect::ZERO;
        let mut right = send.x - g;
        if let Some(text) = self.counter_text() {
            let w = text_w(&text, t.type_scale.label, FontWeight::Medium)
                + if self.is_over_limit() {
                    s.s5 + s.s1
                } else {
                    0.
                };
            counter = Rect::new(right - w, y, w, row_h);
            right = counter.x - g;
        }
        self.counter_rect = counter;
        rects.push(send);
        enabled.push(self.send_enabled());
        self.targets.set(rects, enabled);
        // Slots flow from the left.
        self.slot_rects.clear();
        self.slot_focusable.clear();
        self.slot_overlay.clear();
        let mut x = r.x;
        let mut slot_nodes = Vec::new();
        for j in 0..self.slots.len() {
            let sz = self.slots[j].measure(
                Constraints::loose(Size::new((right - x).max(0.), row_h)),
                ctx,
            );
            let w = sz.width.min((right - x).max(0.));
            let rect = Rect::new(x, y, w, row_h);
            x += w + g;
            let sc = self.item_ctx(ctx, Item::Slot(j));
            let node = self.slots[j].layout(rect, &sc);
            self.slot_focusable.push(focusable(&node));
            self.slot_overlay.push(has_overlay(&node));
            self.slot_rects.push(rect);
            slot_nodes.push(node);
        }
        // Nodes.
        for (i, rect) in self.chip_rects.iter().enumerate() {
            let name = &self.attachments[i];
            let remove = self.targets.rects[i];
            let rn = LayoutNode::new(
                self.targets.ids[i],
                format!("Remove {name}"),
                WidgetRole::Control,
                remove,
            )
            .with_semantics(Semantics::new(AccessRole::Button).named(format!("Remove {name}")))
            .with_interactive(!self.disabled)
            .with_contrast(p.text, p.surface_sunken, true);
            nodes.push(
                LayoutNode::new(
                    self.id.derived(i as u32),
                    name.clone(),
                    WidgetRole::Surface,
                    *rect,
                )
                .with_semantics(
                    Semantics::new(AccessRole::Group).named(format!("Attachment {name}")),
                )
                .with_contrast(p.text, p.surface_sunken, false)
                .with_children(vec![rn]),
            );
        }
        nodes.push(enode);
        nodes.extend(slot_nodes);
        if let Some(text) = self.counter_text() {
            nodes.push(
                LayoutNode::new(
                    self.id.derived(u32::MAX),
                    text.clone(),
                    WidgetRole::Text,
                    counter,
                )
                .with_semantics(Semantics::new(AccessRole::StaticText).named(text))
                .with_contrast(
                    if self.is_over_limit() {
                        p.text
                    } else {
                        p.muted
                    },
                    p.bg,
                    false,
                ),
            );
        }
        let si = self.attachments.len();
        let (fg, bg) = self.send_colors(ctx);
        nodes.push(
            LayoutNode::new(
                self.targets.ids[si],
                self.send_name(),
                WidgetRole::Control,
                send,
            )
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named(self.send_name())
                    .with_shortcut("Enter")
                    .disabled(!self.send_enabled()),
            )
            .with_interactive(self.send_enabled())
            .with_contrast(fg, bg, true),
        );
        LayoutNode::new(self.id, "PromptInput", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Group).named("Message composer"))
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let side = Self::side(ctx);
        let size = t.type_scale.label;
        let radii = CornerRadii::all(t.radii.md);
        if !self.grip.is_empty() {
            let center = self.grip.center();
            let w = (s.s8 + s.s4).min(self.grip.width);
            let mark = Rect::new(center.x - w * 0.5, center.y - s.s1_5 * 0.5, w, s.s1_5);
            let ink = if self.drag.is_some() { p.text } else { p.muted };
            c.fill_rounded_rect(mark, CornerRadii::all(t.radii.pill), ink);
            if ctx.is_focus_visible(self.id) && self.cur == Item::Grip {
                c.draw_focus_ring(self.grip, radii, t.focus_width, t.focus_offset, p.focus);
            }
        }
        for (i, rect) in self.chip_rects.iter().enumerate() {
            let name = &self.attachments[i];
            c.fill_rounded_rect(*rect, radii, p.surface_sunken);
            c.stroke_rounded_rect(*rect, radii, t.border_width(), p.border);
            let icon = Rect::new(rect.x + s.s2, rect.center().y - s.s2, s.s4, s.s4);
            crate::widgets::icon::symbol(c, icon, IconName::File, p.muted, ctx);
            let text = Rect::new(
                icon.right() + s.s1,
                rect.y,
                (rect.right() - side - icon.right() - s.s1 - s.s1).max(0.),
                rect.height,
            );
            // A clipped name keeps its extension: it says what the file is.
            let shown = display_text(name);
            let short = short_name(&shown, text.width, size);
            let short = short.as_deref().unwrap_or(&shown);
            text_in(c, text, short, size, FontWeight::Medium, p.text, false);
            let remove = self.targets.rects[i];
            let inner = radii.inner(0.);
            let fill = state_fill(
                ctx,
                self.targets.hover == Some(i),
                self.targets.pressed == Some(i),
                false,
            );
            if fill.a != 0 {
                c.fill_rounded_rect(remove.inset(Insets::all(s.s0_5)), inner, fill);
            }
            icon_in(c, remove, IconName::Close, p.text, ctx);
            if ctx.is_focus_visible(self.id) && self.cur == Item::Remove(i) {
                c.draw_focus_ring(remove, radii, t.focus_width, t.focus_offset, p.focus);
            }
        }
        self.editor.paint(c, &self.item_ctx(ctx, Item::Editor));
        for (j, slot) in self.slots.iter().enumerate() {
            slot.paint(c, &self.item_ctx(ctx, Item::Slot(j)));
        }
        if let Some(text) = self.counter_text() {
            let r = self.counter_rect;
            let over = self.is_over_limit();
            let mut tr = r;
            if over {
                icon_in(
                    c,
                    Rect::new(r.x, r.y, s.s5, r.height),
                    IconName::Warning,
                    p.danger,
                    ctx,
                );
                tr.x += s.s5 + s.s1;
                tr.width -= s.s5 + s.s1;
            }
            text_in(
                c,
                tr,
                &text,
                size,
                FontWeight::Medium,
                if over { p.text } else { p.muted },
                false,
            );
        }
        let si = self.attachments.len();
        let send = self.targets.rects[si];
        let (fg, bg) = self.send_colors(ctx);
        let hover = self.targets.hover == Some(si) && self.send_enabled();
        let strong = p.accent_scale.step(10);
        let fill = if self.send_enabled()
            && (self.targets.pressed == Some(si) || hover)
            && p.accent_text.contrast_ratio(strong) >= 4.5
        {
            strong
        } else {
            bg
        };
        c.fill_rounded_rect(send, radii, fill);
        if !self.send_enabled() {
            c.stroke_rounded_rect(send, radii, t.border_width(), p.border_subtle);
        }
        let icon = if self.generating {
            IconName::Stop
        } else {
            IconName::ArrowUp
        };
        icon_in(c, send, icon, fg, ctx);
        if ctx.is_focus_visible(self.id) && self.cur == Item::Send {
            c.draw_focus_ring(send, radii, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut resp = EventResponse::IGNORED;
        // An open slot popup owns pointer and keyboard input.
        if let Some(j) = self.slot_overlay.iter().position(|&o| o) {
            if !matches!(e, Event::Tick { .. } | Event::Resize(_)) {
                let sc = UiContext {
                    focused: Some(self.slots[j].id()),
                    ..*ctx
                };
                let r = self.slots[j].handle_event(e, &sc);
                if r.request_focus {
                    self.cur = Item::Slot(j);
                }
                return r;
            }
        }
        if !self.grip.is_empty() && !self.disabled {
            if let Some(response) = self.resize_event(e, ctx) {
                return response;
            }
        }
        match e {
            Event::PointerMove(pos) => {
                resp = resp.merge(
                    self.editor
                        .handle_event(e, &self.item_ctx(ctx, Item::Editor)),
                );
                for j in 0..self.slots.len() {
                    let sc = self.item_ctx(ctx, Item::Slot(j));
                    resp = resp.merge(self.slots[j].handle_event(e, &sc));
                }
                let (r, _) = self.targets.handle(e, self.id, ctx, true);
                resp = resp.merge(r);
                if self.grip.contains_half_open(*pos) && !self.disabled {
                    resp.cursor = Some(CursorIcon::ResizeNS);
                }
                if self.editor_rect.contains_half_open(*pos) {
                    resp.cursor = resp.cursor.or(Some(CursorIcon::Text));
                }
                return resp;
            }
            // The second click of a double-click lands where Send has since become Stop.
            Event::MultiClick { pos, .. }
                if self.targets.hit(*pos) == Some(self.attachments.len()) =>
            {
                self.targets.pressed = None;
                self.captured = None;
                return EventResponse::HANDLED_REPAINT;
            }
            Event::PointerDown { pos, .. } | Event::MultiClick { pos, .. } => {
                if let Some(t) = self.targets.hit(*pos) {
                    let (r, _) = self.targets.handle(e, self.id, ctx, true);
                    self.cur = self.item_of_target(t);
                    self.captured = Some(self.cur);
                    return EventResponse {
                        request_focus: true,
                        ..r
                    };
                }
                if let Some(j) = self
                    .slot_rects
                    .iter()
                    .position(|r| r.contains_half_open(*pos))
                {
                    let sc = UiContext {
                        focused: Some(self.slots[j].id()),
                        ..*ctx
                    };
                    let r = self.slots[j].handle_event(e, &sc);
                    if r.handled || r.request_focus {
                        self.cur = Item::Slot(j);
                        self.captured = Some(self.cur);
                        return EventResponse {
                            request_focus: true,
                            ..r
                        };
                    }
                    return r;
                }
                if self.editor_rect.contains_half_open(*pos) {
                    self.cur = Item::Editor;
                    self.captured = Some(Item::Editor);
                    let ec = UiContext {
                        focused: Some(self.editor.id()),
                        ..*ctx
                    };
                    let r = self.editor.handle_event(e, &ec);
                    return EventResponse {
                        request_focus: true,
                        handled: true,
                        needs_repaint: true,
                        ..r
                    };
                }
                if ctx.is_focused(self.id) {
                    resp = resp.merge(self.editor.handle_event(&Event::FocusLost, ctx));
                    resp.release_focus = true;
                    resp.needs_repaint = true;
                }
                return resp;
            }
            Event::PointerUp { .. } => {
                let (r, act) = self.targets.handle(e, self.id, ctx, true);
                resp = resp.merge(r);
                if let Some(t) = act {
                    let item = self.item_of_target(t);
                    self.activate(item);
                    resp = resp.merge(EventResponse::HANDLED_REPAINT);
                }
                match self.captured.take() {
                    Some(Item::Editor) => {
                        let ec = UiContext {
                            focused: Some(self.editor.id()),
                            ..*ctx
                        };
                        resp = resp.merge(self.editor.handle_event(e, &ec));
                    }
                    Some(Item::Slot(j)) if j < self.slots.len() => {
                        let sc = UiContext {
                            focused: Some(self.slots[j].id()),
                            ..*ctx
                        };
                        resp = resp.merge(self.slots[j].handle_event(e, &sc));
                    }
                    _ => {}
                }
                return resp;
            }
            Event::Scroll { pos, .. } => {
                if self.editor_rect.contains_half_open(*pos) {
                    return self
                        .editor
                        .handle_event(e, &self.item_ctx(ctx, Item::Editor));
                }
                return resp;
            }
            Event::FocusLost => {
                self.captured = None;
                self.targets.clear_focus();
                resp = resp.merge(self.editor.handle_event(e, ctx));
                for slot in &mut self.slots {
                    resp = resp.merge(slot.handle_event(e, ctx));
                }
                resp.needs_repaint = true;
                return resp;
            }
            Event::Tick { .. } | Event::Resize(_) => {
                resp = resp.merge(
                    self.editor
                        .handle_event(e, &self.item_ctx(ctx, Item::Editor)),
                );
                for j in 0..self.slots.len() {
                    let sc = self.item_ctx(ctx, Item::Slot(j));
                    resp = resp.merge(self.slots[j].handle_event(e, &sc));
                }
                return resp;
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                if *key == Key::Tab {
                    return self.tab(modifiers.shift);
                }
                match self.cur {
                    Item::Editor => {
                        let composing = self.editor.composition().is_some();
                        if *key == Key::Enter && !modifiers.shift && !modifiers.alt && !composing {
                            if self.generating || self.disabled {
                                return EventResponse::HANDLED_REPAINT;
                            }
                            self.submit();
                            return EventResponse::HANDLED_REPAINT;
                        }
                    }
                    Item::Remove(_) | Item::Send => {
                        if matches!(key, Key::Enter | Key::Character(' ')) {
                            let item = self.cur;
                            if self.targets.enabled.get(self.target_of(item).unwrap_or(0))
                                == Some(&true)
                            {
                                self.activate(item);
                            }
                            return EventResponse::HANDLED_REPAINT;
                        }
                        return EventResponse::IGNORED;
                    }
                    Item::Grip => return EventResponse::IGNORED,
                    Item::Slot(_) => {}
                }
                let item = self.cur;
                return self.editor_or_slot(item, e, ctx);
            }
            _ => {}
        }
        let item = self.cur;
        self.editor_or_slot(item, e, ctx)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let child = self.item_ctx(ctx, self.cur);
        match self.cur {
            Item::Editor => {
                let caret = self.editor.ime_cursor_rect(&child)?;
                crate::input::set_ime_kind(crate::input::TextKind::Message);
                Some(caret)
            }
            Item::Slot(i) => self.slots.get(i)?.ime_cursor_rect(&child),
            _ => None,
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.grip_id() && !self.disabled && !self.grip.is_empty() {
            match action {
                AccessAction::SetValueNumber(n) if n.is_finite() => {
                    self.resize(Some(*n as f32), ctx)
                }
                AccessAction::Increment => self.adjust(true, ctx),
                AccessAction::Decrement => self.adjust(false, ctx),
                AccessAction::Focus => {}
                _ => return EventResponse::IGNORED,
            }
            self.cur = Item::Grip;
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        if let Some(i) = self.targets.index_of(target) {
            let item = self.item_of_target(i);
            return match action {
                AccessAction::Press if self.targets.enabled[i] => {
                    let center = self.targets.rects[i].center();
                    pointer_action(self, center, ctx)
                }
                AccessAction::Focus => {
                    self.cur = item;
                    EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    }
                }
                _ => EventResponse::IGNORED,
            };
        }
        let focused = UiContext {
            focused: Some(self.editor.id()),
            ..*ctx
        };
        let r = self
            .editor
            .handle_accessibility_action(target, action, &focused);
        if r.handled || r.needs_repaint || r.request_focus {
            if r.request_focus {
                self.cur = Item::Editor;
            }
            return r;
        }
        for j in 0..self.slots.len() {
            let sc = self.item_ctx(ctx, Item::Slot(j));
            let r = self.slots[j].handle_accessibility_action(target, action, &sc);
            if r.handled || r.needs_repaint || r.request_focus {
                if r.request_focus {
                    self.cur = Item::Slot(j);
                }
                return r;
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
}

impl PromptInput {
    fn grip_id(&self) -> WidgetId {
        self.id.derived(u32::MAX - 1)
    }
    fn cancel_drag(&mut self) {
        if let Some((_, _, before)) = self.drag.take() {
            self.fixed = before;
        }
    }
    fn resize(&mut self, h: Option<f32>, ctx: &UiContext<'_>) {
        self.fixed = h.map(|h| h.clamp(Self::minimum(ctx), self.ceiling));
        self.height_change = Some(self.fixed);
    }
    fn adjust(&mut self, up: bool, ctx: &UiContext<'_>) {
        let line = font::line_height(crate::widgets::copy_size(ctx));
        self.resize(
            Some(self.editor_rect.height + if up { line } else { -line }),
            ctx,
        );
    }
    fn resize_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        use crate::MouseButton::Left;
        let mut r = EventResponse::HANDLED_REPAINT;
        match e {
            Event::MultiClick {
                pos,
                button: Left,
                count: 2,
                ..
            } if self.grip.contains_half_open(*pos) => {
                self.drag = None;
                self.resize(None, ctx);
                self.cur = Item::Grip;
                r.request_focus = true;
            }
            Event::PointerDown {
                pos, button: Left, ..
            } if self.grip.contains_half_open(*pos) => {
                self.cur = Item::Grip;
                self.drag = Some((pos.y, self.editor_rect.height, self.fixed));
                r.request_focus = true;
                r.cursor = Some(CursorIcon::ResizeNS);
            }
            Event::PointerMove(pos)
            | Event::PointerUp {
                pos, button: Left, ..
            } if self.drag.is_some() => {
                let (start, height, _) = self.drag?;
                let next = (height + start - pos.y).clamp(Self::minimum(ctx), self.ceiling);
                if matches!(e, Event::PointerMove(_)) {
                    self.fixed = Some(next);
                    r.cursor = Some(CursorIcon::ResizeNS);
                } else if pos.y == start {
                    self.cancel_drag();
                } else {
                    self.drag = None;
                    self.resize(Some(next), ctx);
                }
            }
            Event::FocusLost => {
                self.cancel_drag();
                return None;
            }
            Event::KeyDown { key, .. } if self.cur == Item::Grip && ctx.is_focused(self.id) => {
                match key {
                    Key::ArrowUp | Key::ArrowDown => self.adjust(*key == Key::ArrowUp, ctx),
                    Key::Enter | Key::Home => self.resize(None, ctx),
                    Key::Escape if self.drag.is_some() => self.cancel_drag(),
                    _ => return None,
                }
            }
            _ => return None,
        }
        Some(r)
    }
    fn send_colors(&self, ctx: &UiContext<'_>) -> (crate::Color, crate::Color) {
        let p = &ctx.theme.palette;
        if self.send_enabled() {
            (p.accent_text, p.accent)
        } else {
            (p.muted, p.surface_sunken)
        }
    }
    fn editor_or_slot(&mut self, item: Item, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match item {
            Item::Slot(j) if j < self.slots.len() => {
                let sc = self.item_ctx(ctx, item);
                self.slots[j].handle_event(e, &sc)
            }
            _ => self
                .editor
                .handle_event(e, &self.item_ctx(ctx, Item::Editor)),
        }
    }
    fn tab(&mut self, back: bool) -> EventResponse {
        let order = self.order();
        let Some(pos) = order.iter().position(|&i| i == self.cur) else {
            self.cur = Item::Editor;
            return EventResponse::IGNORED;
        };
        let next = if back {
            pos.checked_sub(1)
        } else {
            Some(pos + 1).filter(|&n| n < order.len())
        };
        match next {
            Some(n) => {
                self.cur = order[n];
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            None => {
                self.cur = Item::Editor;
                EventResponse::IGNORED
            }
        }
    }
}

impl CompletionEditor for PromptInput {
    fn completion_revision(&self, range: Range<usize>) -> Option<u64> {
        let writing = self.cur == Item::Editor && !self.disabled;
        writing.then(|| self.editor.completion_revision(range))?
    }
    fn insert_completion(&mut self, intent: &CompletionIntent, text: &str, mention: bool) -> bool {
        self.editor.insert_completion(intent, text, mention)
    }
}
