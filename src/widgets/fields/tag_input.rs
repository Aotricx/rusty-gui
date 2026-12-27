//! A text field whose entries become tags.
mod identity;
use super::FieldFrame;
use crate::clipboard::Clipboard;
use crate::widgets::{TextBox, icon::draw_icon, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, IconName, Key, LayoutNode, MouseButton, Point, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon,
};
pub use identity::IdentityToken;
use std::collections::HashMap;

#[derive(Debug)]
struct Tag {
    id: WidgetId,
    text: String,
    problem: Option<String>,
    edit_id: WidgetId,
    identity: Option<Box<IdentityToken>>,
    place: Rect,
}

impl Tag {
    fn label(&self) -> &str {
        self.identity.as_ref().map_or(self.text.as_str(), |e| {
            if e.label.is_empty() || e.ambiguous {
                &self.text
            } else {
                &e.label
            }
        })
    }
    fn name(&self) -> String {
        let value = crate::untrusted::display_text(&self.text);
        match &self.identity {
            Some(e) if !e.label.is_empty() && e.label != self.text => {
                format!("{}, {}", e.label, value)
            }
            _ => value.into_owned(),
        }
    }
}
/// Collects words as tags: labels, people to invite, addresses of a mail.
///
/// Enter or a comma turns the text into a tag, and a pasted list becomes many. Backspace in the
/// empty field first chooses the last tag and then removes it. Known tags are offered as gray
/// text behind the cursor, and Tab takes them. A tag that is there already is pointed out
/// instead of added twice.
///
/// ```
/// use rusty_gui::TagInput;
/// let mut tags = TagInput::new(["design"])
///     .with_placeholder("Add a label")
///     .with_suggestions(["desktop", "docs", "bug"]);
/// assert!(tags.add("urgent") && !tags.add("Design"));
/// assert_eq!(tags.tags().collect::<Vec<_>>(), ["design", "urgent"]);
/// ```
#[derive(Debug)]
pub struct TagInput {
    id: WidgetId,
    bounds: Rect,
    field: TextBox,
    tags: Vec<Tag>,
    positions: HashMap<String, usize>,
    known: Vec<String>,
    /// The chosen tag.
    cursor: Option<usize>,
    hover: Option<(usize, bool)>,
    pressed: Option<(usize, bool)>,
    hovered: bool,
    disabled: bool,
    limit: usize,
    label: String,
    check: Option<Check>,
    tokenizer: Option<Tokenizer>,
    editable: bool,
    last_edit: Option<String>,
    edited_id: Option<String>,
    changed: bool,
}
type Check = super::Own<dyn Fn(&str) -> Result<(), String>>;
type Tokenizer = super::Own<dyn Fn(&str, bool) -> (Vec<String>, String)>;
impl TagInput {
    /// A field with some tags. Empty ones and doubles are left out.
    #[must_use]
    pub fn new(tags: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let mut input = Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            field: TextBox::new().with_frameless(true),
            tags: Vec::new(),
            positions: HashMap::new(),
            known: Vec::new(),
            cursor: None,
            hover: None,
            pressed: None,
            hovered: false,
            disabled: false,
            limit: usize::MAX,
            label: "Tags".into(),
            check: None,
            tokenizer: None,
            editable: false,
            last_edit: None,
            edited_id: None,
            changed: false,
        };
        // A column of a spreadsheet becomes one tag for every line.
        input.field.joint = ',';
        for tag in tags {
            input.add(tag);
        }
        input
    }
    /// The hint in the field while there is no tag.
    #[must_use]
    pub fn with_placeholder(mut self, hint: impl Into<String>) -> Self {
        self.field.set_placeholder(hint);
        self
    }
    /// What is collected, for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// Tags that are offered while the person types.
    #[must_use]
    pub fn with_suggestions(mut self, known: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.known = known.into_iter().map(Into::into).collect();
        self
    }
    /// The most tags there can be.
    #[must_use]
    pub fn with_limit(mut self, limit: usize) -> Self {
        self.limit = limit;
        self
    }
    /// Marks tags that do not pass, such as an address without an @. They stay in the field so
    /// that they can be put right: ask [`Self::is_valid`] before going on.
    #[must_use]
    pub fn with_check(self, check: impl Fn(&str) -> bool + 'static) -> Self {
        self.with_validation(move |s| {
            if check(s) {
                Ok(())
            } else {
                Err("not valid".into())
            }
        })
    }
    /// Validates each committed token and describes a failure to assistive technology.
    #[must_use]
    pub fn with_validation(mut self, check: impl Fn(&str) -> Result<(), String> + 'static) -> Self {
        for tag in &mut self.tags {
            tag.problem = check(&tag.text).err();
        }
        self.check = Some(super::Own(Box::new(check)));
        self
    }
    /// Reason the token at this position failed validation.
    pub fn invalid_reason(&self, index: usize) -> Option<&str> {
        self.tags.get(index)?.problem.as_deref()
    }
    /// Supplies complete tokens and a draft remainder. The second argument is true for
    /// an explicit commit such as Enter. Leave incomplete input in the remainder.
    /// If the supplied tokens exceed the tag limit, the whole draft stays editable.
    #[must_use]
    pub fn with_tokenizer(
        mut self,
        split: impl Fn(&str, bool) -> (Vec<String>, String) + 'static,
    ) -> Self {
        self.tokenizer = Some(super::Own(Box::new(split)));
        // Carry line boundaries through the single-line clipboard adapter.
        self.field.joint = '\u{2028}';
        self
    }
    /// Enables editing by pressing a chip, Enter on a chosen chip, or Backspace
    /// in an empty draft. The trailing cross still removes the chip directly.
    #[must_use]
    pub fn with_edit_on_backspace(mut self, enabled: bool) -> Self {
        self.editable = enabled;
        self
    }
    /// Replaces only the text that has yet to be committed.
    pub fn set_draft(&mut self, text: impl Into<String>) {
        self.cursor = None;
        self.field.set_value(text);
        self.field.set_caret(self.field.value().chars().count());
    }
    /// The most recent token returned to the draft by the person.
    pub fn take_edit(&mut self) -> Option<String> {
        self.last_edit.take()
    }
    /// Returns a token to the field. Refuses to overwrite an unfinished draft.
    pub fn edit(&mut self, index: usize) -> bool {
        if self.disabled
            || index >= self.tags.len()
            || (!self.draft().is_empty() && !self.commit_draft().is_empty())
        {
            return false;
        }
        self.edited_id = self.identity(index).map(|id| id.id().to_owned());
        let Some(text) = self.remove(index) else {
            return false;
        };
        self.set_draft(&text);
        self.last_edit = Some(text);
        self.changed = true;
        true
    }
    /// Pastes from this clipboard instead of the one of the system.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.field = self.field.with_clipboard(clipboard);
        self
    }
    /// Ignores input.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        self.field.set_disabled(disabled);
        (self.cursor, self.hover, self.pressed) = (None, None, None);
    }
    /// The tags in their order.
    pub fn tags(&self) -> impl Iterator<Item = &str> + '_ {
        self.tags.iter().map(|t| t.text.as_str())
    }
    /// Whether every tag passes the check.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.tags.iter().all(|t| t.problem.is_none())
    }
    /// Text that is not a tag yet.
    #[must_use]
    pub fn draft(&self) -> &str {
        self.field.value()
    }
    /// Adds a tag. Whether it was new and there was room.
    pub fn add(&mut self, tag: impl Into<String>) -> bool {
        let tag: String = tag.into();
        let tag = tag.trim();
        if tag.is_empty() || self.tags.len() >= self.limit || self.find(tag).is_some() {
            return false;
        }
        self.positions.insert(tag.to_lowercase(), self.tags.len());
        self.tags.push(Tag {
            id: WidgetId::next(),
            problem: self.check.as_ref().and_then(|check| (check.0)(tag).err()),
            edit_id: WidgetId::next(),
            identity: None,
            text: tag.into(),
            place: Rect::ZERO,
        });
        true
    }
    /// Takes a tag away.
    pub fn remove(&mut self, index: usize) -> Option<String> {
        if index >= self.tags.len() {
            return None;
        }
        (self.cursor, self.hover, self.pressed) = (None, None, None);
        let tag = self.tags.remove(index);
        if tag.identity.is_some() {
            self.disambiguate();
        }
        let removed = tag.text;
        self.positions.remove(&removed.to_lowercase());
        for (i, tag) in self.tags.iter().enumerate().skip(index) {
            self.positions.insert(tag.text.to_lowercase(), i);
        }
        Some(removed)
    }
    /// Takes all tags away, and what is written and not a tag yet.
    pub fn clear(&mut self) {
        (self.cursor, self.hover, self.pressed) = (None, None, None);
        self.last_edit = None;
        self.edited_id = None;
        self.positions.clear();
        self.tags.clear();
        self.field.set_value("");
    }
    /// Whether the person added or removed tags since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    fn find(&self, tag: &str) -> Option<usize> {
        self.positions.get(&tag.to_lowercase()).copied()
    }
    /// Attempts to commit the current draft. Returns anything the tokenizer
    /// could not finish or that did not fit the configured limit.
    pub fn commit_draft(&mut self) -> &str {
        self.parse(true);
        self.draft()
    }

    fn parse(&mut self, force: bool) {
        let text = self.draft();
        if text.is_empty() {
            return;
        }
        let (parts, mut remainder) = if let Some(split) = &self.tokenizer {
            (split.0)(&text.replace('\u{2028}', "\n"), force)
        } else if force || text.contains(is_end) {
            (
                text.split(is_end).map(str::to_owned).collect(),
                String::new(),
            )
        } else {
            return;
        };
        if parts.is_empty() && remainder == text {
            return;
        }
        // A custom split has no inverse. Preserve the original delimiters when
        // the batch does not fit so it can be retried after removing a tag.
        let room = self.limit.saturating_sub(self.tags.len());
        if self.tokenizer.is_some() && parts.len() > room {
            let mut fresh = std::collections::HashSet::new();
            for part in &parts {
                let key = part.trim().to_lowercase();
                if !key.is_empty() && !self.positions.contains_key(&key) {
                    fresh.insert(key);
                    if fresh.len() > room {
                        return;
                    }
                }
            }
        }
        let mut twice = None;
        let mut overflow = Vec::new();
        for part in parts {
            if self.add(&part) {
                self.changed = true;
            } else if !part.trim().is_empty() {
                if let Some(i) = self.find(part.trim()) {
                    twice = Some(i);
                } else {
                    overflow.push(part);
                }
            }
        }
        if !overflow.is_empty() {
            if !remainder.is_empty() {
                overflow.push(remainder);
            }
            remainder = overflow.join(", ");
        }
        if remainder != self.draft() {
            self.set_draft(remainder.replace('\n', "\u{2028}"));
        }
        if self.draft().is_empty() {
            self.cursor = twice;
        }
    }
    /// The first known tag that begins with the draft, and how it goes on.
    fn offer(&self) -> Option<(&str, &str)> {
        let draft = self.field.value().trim_start();
        let from = draft.chars().count();
        if from == 0 || self.field.caret() < self.field.value().chars().count() {
            return None;
        }
        let known = self.known.iter().find(|k| {
            let mut begin = k.chars().flat_map(char::to_lowercase);
            k.chars().count() > from
                && draft
                    .chars()
                    .flat_map(char::to_lowercase)
                    .all(|c| begin.next() == Some(c))
                && self.find(k).is_none()
        })?;
        let (at, _) = known.char_indices().nth(from)?;
        Some((known, &known[at..]))
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let focused = ctx.is_focused(self.id) && self.cursor.is_none();
        UiContext {
            focused: focused.then(|| self.field.id()),
            ..*ctx
        }
    }
    /// Places the tags in rows of `width` and returns where the field goes.
    fn flow(&self, r: Rect, ctx: &UiContext<'_>, mut put: impl FnMut(usize, Rect)) -> Rect {
        let t = ctx.theme;
        let s = t.spacing;
        let pad = s.s1;
        let gap = if ctx.compact { s.touch_gap } else { s.s1 };
        let high = if ctx.compact {
            ctx.control_height()
        } else {
            (ctx.control_height() - pad * 2.).max(t.control_heights.xs)
        };
        let size = t.type_scale.copy;
        let right = r.right() - pad;
        let (mut x, mut y) = (r.x + pad, r.y + pad);
        for (i, tag) in self.tags.iter().enumerate() {
            let text = font::measure_text(tag.label(), size, FontWeight::Medium).width
                + if tag.identity.as_ref().is_some_and(|e| e.avatar.is_some()) {
                    t.control_heights.xs + s.s1
                } else {
                    0.
                };
            let sign = if tag.problem.is_none() {
                0.
            } else {
                s.s4 + s.s1
            };
            let label = (text.ceil() + t.border_width() + sign + s.s2).max(high);
            let wide = (label + gap + high).min(right - r.x - pad);
            if x + wide > right && x > r.x + pad {
                (x, y) = (r.x + pad, y + high + gap);
            }
            put(i, Rect::new(x, y, wide, high));
            x += wide + gap;
        }
        let words = font::measure_text(self.field.value(), size, FontWeight::Regular).width;
        // While nothing is written, a cursor behind the last tag needs little room, but always the
        // smallest target after the indent below, whatever the density.
        let least = if self.field.value().is_empty() {
            let target = if ctx.compact {
                ctx.control_height()
            } else {
                t.control_heights.xs
            };
            target.max(s.s6) + s.s1
        } else {
            (words + s.s8).max(s.s8 * 2.)
        };
        let least = least.min(right - r.x - pad);
        if x + least > right && !self.tags.is_empty() {
            (x, y) = (r.x + pad, y + high + gap);
        }
        // Text begins where the text of a tag would.
        x += if x > r.x + pad { s.s1 } else { s.s2 };
        Rect::new(
            x,
            if ctx.compact { y } else { y - pad },
            (right - x).max(0.),
            if ctx.compact { high } else { high + pad * 2. },
        )
    }
    fn body(place: Rect, ctx: &UiContext<'_>) -> Rect {
        let gap = if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s1
        };
        Rect::new(
            place.x,
            place.y,
            (place.width - place.height - gap).max(0.),
            place.height,
        )
    }
    fn close(place: Rect) -> Rect {
        Rect::new(
            place.right() - place.height,
            place.y,
            place.height,
            place.height,
        )
    }
}
/// What ends a tag.
fn is_end(c: char) -> bool {
    matches!(c, ',' | ';' | '\n' | '\r' | '\t')
}
impl Widget for TagInput {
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
        let full = if c.max_width.is_finite() {
            c.max_width
        } else {
            ctx.theme.spacing.s8 * 14.
        };
        let wide = full.max(c.min_width);
        let field = self.flow(Rect::new(0., 0., wide, 0.), ctx, |_, _| {});
        c.constrain(Size::new(
            wide,
            field.bottom()
                + if ctx.compact {
                    ctx.theme.spacing.s1
                } else {
                    0.
                },
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let mut places = vec![Rect::ZERO; self.tags.len()];
        let place = self.flow(r, ctx, |i, place| places[i] = place);
        for (tag, place) in self.tags.iter_mut().zip(places) {
            tag.place = place;
            if let Some(face) = tag.identity.as_mut().and_then(|e| e.avatar.as_mut()) {
                let t = ctx.theme;
                let x = place.x
                    + t.spacing.s2
                    + if tag.problem.is_some() {
                        t.spacing.s4 + t.spacing.s1
                    } else {
                        0.
                    };
                let inset = t.spacing.s0_5;
                face.layout(
                    Rect::new(
                        x,
                        place.y + inset,
                        t.control_heights.xs,
                        (place.height - inset * 2.).max(0.),
                    ),
                    ctx,
                );
            }
        }
        let mut field = self.field.layout(place, &self.child(ctx));
        // The whole is one text field for a screen reader, with a button for every tag.
        if let Some(semantics) = field.semantics.as_mut() {
            semantics.states.hidden = true;
        }
        let p = &ctx.theme.palette;
        let mut nodes = vec![field];
        for tag in &self.tags {
            let sign = tag
                .problem
                .as_ref()
                .map_or_else(String::new, |s| format!(", {s}"));
            if self.editable {
                nodes.push(
                    LayoutNode::new(
                        tag.edit_id,
                        "Edit tag",
                        WidgetRole::Text,
                        Self::body(tag.place, ctx),
                    )
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(format!("Edit {}{sign}", tag.name()))
                            .disabled(self.disabled)
                            .with_actions(&[AccessActionKind::Press]),
                    ),
                );
            }
            nodes.push(
                LayoutNode::new(tag.id, "Tag", WidgetRole::Text, Self::close(tag.place))
                    .with_contrast(p.text, p.surface_control, false)
                    .with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(format!("Remove {}{sign}", tag.name()))
                            .disabled(self.disabled)
                            .with_actions(&[AccessActionKind::Press]),
                    ),
            );
        }
        let list: Vec<_> = self.tags.iter().map(Tag::name).collect();
        let mut says = list.join(", ");
        if let Some(i) = self.cursor {
            says = format!("{} chosen, Delete removes it", self.tags[i].name());
        }
        LayoutNode::new(self.id, "TagInput", WidgetRole::Control, r)
            .with_interactive(!self.disabled)
            .with_semantics(
                Semantics::new(AccessRole::TextBox)
                    .named(&self.label)
                    .described(says)
                    .with_placeholder(self.field.placeholder())
                    .with_text_value(self.field.value())
                    .invalid(!self.is_valid())
                    .disabled(self.disabled)
                    .with_actions(&[AccessActionKind::Focus, AccessActionKind::SetValue]),
            )
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        FieldFrame {
            id: self.id,
            hovered: self.hovered,
            disabled: self.disabled,
            error: false,
        }
        .paint(c, self.bounds, ctx);
        c.push_clip(self.bounds);
        let size = t.type_scale.copy;
        for (i, tag) in self.tags.iter().enumerate() {
            let place = tag.place;
            let round = CornerRadii::all(t.radii.control()).inner(s.s1);
            let chosen = self.cursor == Some(i);
            let (fill, edge): (Color, Color) = if self.pressed == Some((i, false)) {
                (p.press, p.border)
            } else if chosen {
                (p.selected, p.focus)
            } else if tag.problem.is_none() {
                (
                    if self.editable && self.hover == Some((i, false)) {
                        p.hover
                    } else {
                        p.surface_control
                    },
                    p.border,
                )
            } else {
                (p.surface, p.danger)
            };
            c.fill_rounded_rect(place, round, fill);
            let wide = if chosen {
                t.focus_width
            } else {
                t.border_width()
            };
            c.stroke_rounded_rect(place, round, wide, edge);
            let mut x = place.x + s.s2;
            if tag.problem.is_some() {
                let icon = Rect::new(x, place.center().y - s.s2, s.s4, s.s4);
                draw_icon(c, icon, IconName::Warning, t.focus_width, p.danger);
                x += s.s4 + s.s1;
            }
            if let Some(face) = tag.identity.as_ref().and_then(|e| e.avatar.as_ref()) {
                face.paint(c, ctx);
                x += t.control_heights.xs + s.s1;
            }
            let close = Self::close(place);
            let row = Rect::new(
                x,
                place.y,
                (Self::body(place, ctx).right() - x).max(0.),
                place.height,
            );
            let ink = if self.disabled { p.muted } else { p.text };
            line_label(c, row, tag.label(), size, FontWeight::Medium, ink, false);
            let hot = self.hover == Some((i, true));
            if hot {
                let pad = s.s0_5;
                let fill = if self.pressed == Some((i, true)) {
                    p.press
                } else {
                    p.hover
                };
                c.fill_rounded_rect(close.inset(crate::Insets::all(pad)), round.inner(pad), fill);
            }
            let d = s.s3;
            let at = close.center();
            let icon = Rect::new(at.x - d * 0.5, at.y - d * 0.5, d, d);
            let ink = if hot { p.text } else { p.muted };
            draw_icon(c, icon, IconName::Close, t.focus_width * 0.75, ink);
        }
        if self.tags.is_empty() || !self.field.value().is_empty() || ctx.is_focused(self.id) {
            let hint = !self.tags.is_empty() && self.field.value().is_empty();
            // The hint is for the empty field only.
            if !hint || !self.field.placeholder().is_empty() && self.tags.is_empty() {
                self.field.paint(c, &self.child(ctx));
            } else {
                let inner = self.field.text_rect();
                if self.field.is_caret_visible(&self.child(ctx)) {
                    let high = font::line_height(size) * 0.85;
                    let bar = Rect::new(inner.x, inner.center().y - high * 0.5, 1.5, high);
                    c.fill_rounded_rect(bar, CornerRadii::all(0.75), p.text);
                }
            }
        }
        if let Some((_, rest)) = self.offer().filter(|_| ctx.is_focused(self.id)) {
            let inner = self.field.text_rect();
            let size = crate::widgets::copy_size(ctx);
            let weight = FontWeight::Regular;
            let x = inner.x + font::measure_text(self.field.value(), size, weight).width;
            let y = inner.center().y - font::line_height(size) * 0.5;
            c.draw_text(rest, Point::new(x, y), size, weight, p.muted);
        }
        c.pop_clip();
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.field.ime_cursor_rect(&self.child(ctx))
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
        if matches!(action, AccessAction::Press) {
            if let Some(i) = self
                .tags
                .iter()
                .position(|t| self.editable && t.edit_id == target)
            {
                self.edit(i);
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            if let Some(i) = self.tags.iter().position(|t| t.id == target) {
                self.changed |= self.remove(i).is_some();
                return EventResponse::HANDLED_REPAINT;
            }
        }
        if let (true, AccessAction::SetValueText(text)) = (target == self.id, action) {
            self.set_draft(text.as_str());
            return EventResponse::HANDLED_REPAINT;
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.disabled {
            return EventResponse::IGNORED;
        }
        let hit = |p: Point| {
            let i = self
                .tags
                .iter()
                .position(|t| t.place.contains_half_open(p))?;
            let place = self.tags[i].place;
            let close = Self::close(place).contains_half_open(p);
            (close || Self::body(place, ctx).contains_half_open(p)).then_some((i, close))
        };
        let taken = EventResponse {
            request_focus: true,
            request_tick: true,
            ..EventResponse::HANDLED_REPAINT
        };
        match e {
            Event::PointerMove(pos) => {
                let old = (self.hover, self.hovered);
                self.hover = hit(*pos);
                self.hovered = self.bounds.contains_half_open(*pos);
                if self.hover.is_some() {
                    return EventResponse {
                        needs_repaint: old != (self.hover, self.hovered),
                        cursor: Some(CursorIcon::Pointer),
                        ..EventResponse::IGNORED
                    };
                }
                let child = self.child(ctx);
                let mut r = self.field.handle_event(e, &child);
                r.needs_repaint |= old != (self.hover, self.hovered);
                if self.hovered {
                    r.cursor = Some(CursorIcon::Text);
                }
                return r;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some((i, close)) = hit(*pos) {
                    self.hover = Some((i, close));
                    if close || self.editable {
                        self.pressed = Some((i, close));
                    } else {
                        self.cursor = Some(i);
                    }
                    return taken;
                }
                self.cursor = None;
                let inside = self.bounds.contains_half_open(*pos);
                let child = self.child(ctx);
                let mut r = self.field.handle_event(e, &child);
                if inside {
                    // Anywhere in the frame leads to the text.
                    r = r.merge(taken);
                    r.release_focus = false;
                } else {
                    r.release_focus |= ctx.is_focused(self.id);
                }
                return r;
            }
            Event::PointerUp { pos, .. } if self.pressed.is_some() => {
                if let Some((i, close)) =
                    self.pressed.take().filter(|part| Some(*part) == hit(*pos))
                {
                    if close {
                        self.changed |= self.remove(i).is_some();
                    } else {
                        self.edit(i);
                    }
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost => (self.cursor, self.pressed) = (None, None),
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                let empty = self.field.value().is_empty();
                let plain = !(modifiers.ctrl || modifiers.meta || modifiers.alt);
                let start = self.field.caret() == 0 && self.field.selection().is_none();
                if let Some(i) = self.cursor {
                    match key {
                        Key::Enter if self.editable => {
                            self.edit(i);
                        }
                        Key::ArrowLeft => self.cursor = Some(i.saturating_sub(1)),
                        Key::ArrowRight => {
                            self.cursor = Some(i + 1).filter(|i| *i < self.tags.len());
                        }
                        Key::Home => self.cursor = Some(0),
                        Key::End | Key::Escape => self.cursor = None,
                        Key::Backspace | Key::Delete => {
                            self.changed |= self.remove(i).is_some();
                            let left = self.tags.len();
                            self.cursor = match key {
                                Key::Delete => Some(i).filter(|i| *i < left),
                                _ => i.checked_sub(1),
                            };
                        }
                        // Typing goes on in the field.
                        Key::Character(_) if plain => {
                            self.cursor = None;
                            let child = self.child(ctx);
                            return self.field.handle_event(e, &child).merge(EventResponse {
                                needs_repaint: true,
                                ..EventResponse::IGNORED
                            });
                        }
                        _ => return EventResponse::IGNORED,
                    }
                    return taken;
                }
                let offer = self.offer().map(|o| o.0.to_owned());
                match key {
                    Key::Backspace | Key::ArrowLeft if start && !self.tags.is_empty() && plain => {
                        if *key == Key::ArrowLeft || empty {
                            if self.editable && *key == Key::Backspace {
                                self.edit(self.tags.len() - 1);
                            } else {
                                self.cursor = Some(self.tags.len() - 1);
                            }
                            return taken;
                        }
                    }
                    Key::Enter if !empty => {
                        self.commit_draft();
                        return taken;
                    }
                    Key::Tab | Key::ArrowRight if offer.is_some() && !modifiers.shift => {
                        self.field.set_value(offer.unwrap_or_default());
                        self.commit_draft();
                        return taken;
                    }
                    Key::Escape if !empty => {
                        self.field.set_value("");
                        return taken;
                    }
                    _ => {}
                }
            }
            Event::TextInput(_) if self.cursor.is_some() => self.cursor = None,
            _ => {}
        }
        let child = self.child(ctx);
        let normalized;
        let event = match e {
            Event::TextInput(text) if text.contains(['\r', '\n', '\t']) => {
                normalized = Event::TextInput(
                    text.replace(['\r', '\n', '\t'], &self.field.joint.to_string()),
                );
                &normalized
            }
            _ => e,
        };
        let r = self.field.handle_event(event, &child);
        if self.field.composition().is_none()
            && matches!(
                e,
                Event::TextInput(_)
                    | Event::KeyDown { .. }
                    | Event::Ime(_)
                    | Event::PointerUp { .. }
            )
        {
            self.parse(false);
        }
        r
    }
}

/// Splits a recipient draft outside double quotes and backslash escapes.
/// Enter accepts a complete final entry. Unmatched quotes or a trailing
/// backslash leave that entry in the draft. Validation is the caller's job.
pub fn recipient_tokens(text: &str, commit: bool) -> (Vec<String>, String) {
    let (mut quoted, mut escape, mut start) = (false, false, 0);
    let mut tokens = Vec::new();
    for (i, ch) in text.char_indices() {
        if escape {
            escape = false;
            continue;
        }
        match ch {
            '\\' => escape = true,
            '"' => quoted = !quoted,
            c if !quoted && is_end(c) => {
                let token = text[start..i].trim();
                if !token.is_empty() {
                    tokens.push(token.to_owned());
                }
                start = i + ch.len_utf8();
            }
            _ => {}
        }
    }
    let rest = &text[start..];
    if commit && !quoted && !escape {
        if !rest.trim().is_empty() {
            tokens.push(rest.trim().to_owned());
        }
        (tokens, String::new())
    } else {
        (tokens, rest.to_owned())
    }
}
