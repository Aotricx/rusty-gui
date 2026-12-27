//! A windowed activity log whose source, filters and clipboard belong to the host.
use super::{
    agent::kit::{RowList, row_focus},
    label, line_label,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Button, Canvas, ClipPolicy, Constraints,
    CornerRadii, Event, EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Rect,
    Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, untrusted::display_text,
};
use std::{collections::VecDeque, ops::Range};

/// One record with a unique key and caller-formatted metadata.
pub struct LogRecord {
    key: String,
    time: String,
    severity: String,
    message: String,
    repeat: usize,
}
impl LogRecord {
    /// A single occurrence. Pass display-ready time and severity labels.
    pub fn new(
        key: impl Into<String>,
        time: impl AsRef<str>,
        severity: impl AsRef<str>,
        message: impl AsRef<str>,
    ) -> Self {
        Self {
            key: key.into(),
            time: display_text(time.as_ref()).into_owned(),
            severity: display_text(severity.as_ref()).into_owned(),
            message: display_text(message.as_ref()).into_owned(),
            repeat: 1,
        }
    }
    /// Total occurrences represented by this row.
    #[must_use]
    pub fn with_repeat(mut self, count: usize) -> Self {
        self.repeat = count;
        self
    }
    fn metadata(&self) -> String {
        let mut text = format!("{}   {}", self.time, self.severity);
        if self.repeat > 1 {
            text.push_str(&format!("   ×{}", self.repeat));
        }
        text
    }
}
/// A request for the application. The widget never touches a clipboard.
#[derive(Debug, PartialEq, Eq)]
pub enum LogAction {
    /// Open a record by key.
    Details(String),
    /// Copy a record by key.
    Copy(String),
}
/// A full-page record stream. Scroll away to pause, or resume at the tail.
/// Use [Self::set_records] for filtering and [Self::append] for arrivals.
pub struct LogView {
    id: WidgetId,
    records: Vec<(WidgetId, LogRecord)>,
    list: RowList,
    height: f32,
    cursor: Option<usize>,
    remembered: Option<String>,
    pressed: Option<usize>,
    follow: bool,
    scroll_paused: bool,
    unseen: usize,
    focus: Option<usize>,
    buttons: [Button; 2],
    status: Rect,
    actions: VecDeque<LogAction>,
}
impl Default for LogView {
    fn default() -> Self {
        Self::new()
    }
}
impl LogView {
    /// An empty stream, following new arrivals.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            records: vec![],
            list: RowList::default(),
            height: 0.,
            cursor: None,
            remembered: None,
            pressed: None,
            follow: true,
            scroll_paused: false,
            unseen: 0,
            focus: None,
            buttons: [Button::new("Copy"), Button::new("Pause")],
            status: Rect::ZERO,
            actions: VecDeque::new(),
        }
    }
    /// Replace the filtered view. Keep the first surviving visible record at
    /// its old position and remember a hidden cursor for a later filter change.
    pub fn set_records(&mut self, records: impl IntoIterator<Item = LogRecord>) {
        let visible = self.visible_rows();
        let mut ids: std::collections::HashMap<_, _> = self
            .records
            .iter()
            .map(|(id, record)| (record.key.as_str(), *id))
            .collect();
        let next: Vec<_> = records
            .into_iter()
            .map(|r| {
                let id = ids.remove(r.key.as_str()).unwrap_or_else(WidgetId::next);
                (id, r)
            })
            .collect();
        if !self.follow {
            let index: std::collections::HashMap<_, _> = self.records[visible.clone()]
                .iter()
                .enumerate()
                .map(|(i, (_, r))| (r.key.as_str(), i + visible.start))
                .collect();
            if let Some((old, new)) = next
                .iter()
                .enumerate()
                .filter_map(|(i, (_, r))| Some((*index.get(r.key.as_str())?, i)))
                .min()
            {
                self.list.scroll += (new as f32 - old as f32) * (self.height + self.list.gap);
            }
        }
        self.records = next;
        self.pressed = None;
        self.cursor = self.remembered.as_ref().and_then(|key| self.position(key));
        if self.records.is_empty() {
            self.unseen = 0;
        }
        self.clamp();
    }
    /// Append newly visible records without rebuilding old rows.
    pub fn append(&mut self, records: impl IntoIterator<Item = LogRecord>) {
        let old = self.records.len();
        self.records
            .extend(records.into_iter().map(|r| (WidgetId::next(), r)));
        if !self.follow {
            self.unseen = self.unseen.saturating_add(self.records.len() - old);
        }
        self.clamp();
    }
    fn clamp(&mut self) {
        if self.follow {
            self.list.scroll = self.list.max_scroll(self.records.len(), self.height);
        }
        self.list.clamp(self.records.len(), self.height);
    }
    /// Resume at the newest record or pause at the current position.
    pub fn set_follow(&mut self, on: bool) {
        self.scroll_paused = false;
        if self.follow != on {
            self.buttons[1] = Button::new(if on { "Pause" } else { "Resume" });
        }
        self.follow = on;
        if on {
            self.unseen = 0;
            self.clamp();
        }
    }
    /// Whether arrivals are being followed.
    #[must_use]
    pub fn is_following(&self) -> bool {
        self.follow
    }
    /// Number appended while paused.
    #[must_use]
    pub fn unseen(&self) -> usize {
        self.unseen
    }
    /// Intersecting row indices.
    #[must_use]
    pub fn visible_rows(&self) -> Range<usize> {
        self.list.range(self.records.len(), self.height)
    }
    /// Key of the cursor while present in the filtered stream.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.cursor.map(|i| self.records[i].1.key.as_str())
    }
    /// Take the oldest outstanding application request.
    pub fn take_action(&mut self) -> Option<LogAction> {
        self.actions.pop_front()
    }
    fn position(&self, key: &str) -> Option<usize> {
        self.records.iter().position(|(_, r)| r.key == key)
    }
    /// Pause and move to a record by key. Missing keys leave the view alone.
    pub fn reveal(&mut self, key: &str) -> bool {
        let Some(i) = self.position(key) else {
            return false;
        };
        self.select(i);
        true
    }
    fn select(&mut self, i: usize) {
        self.set_follow(false);
        self.cursor = Some(i);
        self.remembered = Some(self.records[i].1.key.clone());
        self.list.reveal(i, self.records.len(), self.height);
        self.focus = Some(0);
    }
    fn details(&mut self, i: usize) {
        self.select(i);
        self.actions
            .push_back(LogAction::Details(self.records[i].1.key.clone()));
    }
    fn status(&self) -> String {
        if self.follow {
            "Following".into()
        } else if self.unseen == 0 {
            "Paused".into()
        } else {
            format!("{} new", self.unseen)
        }
    }
    fn context<'a>(&self, i: usize, c: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: (c.is_focused(self.id) && self.focus == Some(i + 1))
                .then(|| self.buttons[i].id()),
            ..*c
        }
    }
    fn finish(&mut self, i: usize, mut result: EventResponse) -> EventResponse {
        if result.request_focus {
            self.focus = Some(i + 1);
        }
        if self.buttons[i].was_clicked() {
            if i == 1 {
                self.set_follow(!self.follow);
            } else if let Some(key) = self.selected() {
                self.actions.push_back(LogAction::Copy(key.to_owned()));
            }
        }
        result.release_focus = false;
        result
    }
}
const FOCUS: EventResponse = EventResponse {
    request_focus: true,
    ..EventResponse::HANDLED_REPAINT
};
impl Widget for LogView {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let unit = c.theme.spacing.s8;
        l.constrain(Size::new(unit * 18., unit * 14.))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let t = c.theme;
        let s = t.spacing;
        let h = c.control_height();
        let gap = s.touch_gap;
        let old_stride = self.height + self.list.gap;
        let minimum = (t.type_scale.copy + t.type_scale.meta + s.s6).max(h);
        self.list.gap = if c.compact { gap } else { s.s1 };
        // Fit whole records at the tail. Keep the same first row on resize.
        let available = (r.height - h - gap).max(0.);
        let space = available + self.list.gap;
        let rows = (space / (minimum + self.list.gap)).floor();
        let inset = if rows >= 2. {
            let stride = (space / rows).floor();
            self.height = stride - self.list.gap;
            space - rows * stride
        } else {
            self.height = minimum;
            0.
        };
        self.list.bounds = Rect::new(r.x, r.y + inset, r.width, available - inset);
        if old_stride > 0. {
            self.list.scroll *= (self.height + self.list.gap) / old_stride;
        } else if let Some(i) = self.cursor {
            self.list.reveal(i, self.records.len(), self.height);
        }
        self.clamp();
        let mut root = LayoutNode::new(self.id, "Record log", WidgetRole::Container, r);
        let name = if self.records.is_empty() {
            "No records"
        } else {
            "Records"
        };
        let mut list = LayoutNode::new(
            self.id.derived(0),
            name,
            WidgetRole::Control,
            self.list.bounds,
        )
        .with_interactive(!self.records.is_empty())
        .with_clip_policy(ClipPolicy::ScrollViewport)
        .with_semantics(Semantics::new(AccessRole::ListBox).named(name));
        for i in self.visible_rows() {
            let (id, rec) = &self.records[i];
            let name = format!("{}, {}", rec.metadata(), rec.message);
            list.children.push(
                LayoutNode::new(
                    *id,
                    &name,
                    WidgetRole::Control,
                    self.list.row(i, self.height),
                )
                .with_interactive(true)
                .with_semantics(
                    Semantics::new(AccessRole::ListBoxOption)
                        .named(&name)
                        .selected(self.cursor == Some(i))
                        .with_place(i + 1, self.records.len())
                        .with_actions(&[AccessActionKind::Focus, AccessActionKind::Press]),
                ),
            );
        }
        root.children.push(list);
        self.buttons[0].set_disabled(self.cursor.is_none());
        let mut x = r.right();
        for i in [1, 0] {
            let w = self.buttons[i]
                .measure(Constraints::loose(Size::new((r.width - gap) * 0.5, h)), c)
                .width;
            x -= w;
            let ctx = self.context(i, c);
            root.children
                .push(self.buttons[i].layout(Rect::new(x, r.bottom() - h, w, h), &ctx));
            x -= gap;
        }
        self.status = Rect::new(r.x, r.bottom() - h, (x - r.x).max(0.), h);
        root.children.push(
            LayoutNode::new(
                self.id.derived(1),
                self.status(),
                WidgetRole::Text,
                self.status,
            )
            .with_semantics(Semantics::new(AccessRole::Status).named(self.status())),
        );
        root
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        let p = &t.palette;
        let s = t.spacing;
        canvas.push_clip(self.list.bounds);
        if self.records.is_empty() {
            label(
                canvas,
                self.list.bounds,
                "No records",
                t.type_scale.copy,
                p.muted,
                true,
            );
        }
        for i in self.visible_rows() {
            let r = self.list.row(i, self.height);
            let radii = CornerRadii::all(t.radii.md);
            let selected = self.cursor == Some(i);
            if self.pressed == Some(i) || selected {
                canvas.fill_rounded_rect(
                    r,
                    radii,
                    if self.pressed == Some(i) {
                        p.press
                    } else {
                        p.selected
                    },
                );
            }
            if selected && self.focus == Some(0) && c.is_focus_visible(self.id) {
                row_focus(canvas, r, radii, t);
            }
            let inner = r.inset(Insets::symmetric(s.s3, s.s1));
            let top = Rect::new(inner.x, inner.y, inner.width, inner.height * 0.5);
            let rec = &self.records[i].1;
            label(
                canvas,
                top,
                &rec.metadata(),
                t.type_scale.meta,
                p.muted,
                false,
            );
            line_label(
                canvas,
                Rect::new(top.x, top.bottom(), top.width, top.height),
                &rec.message,
                t.type_scale.copy,
                FontWeight::Regular,
                p.text,
                false,
            );
        }
        self.list.thumb(canvas, self.records.len(), self.height, t);
        canvas.pop_clip();
        label(
            canvas,
            self.status,
            &self.status(),
            t.type_scale.copy,
            p.muted,
            false,
        );
        for (i, b) in self.buttons.iter().enumerate() {
            b.paint(canvas, &self.context(i, c));
        }
    }
    fn wants_tick(&self) -> bool {
        self.buttons.iter().any(Widget::wants_tick)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let n = self.records.len();
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if !c.is_focused(self.id) {
                return EventResponse::IGNORED;
            }
            self.focus = crate::input::ring::next(3, self.focus, modifiers.shift, |i| match i {
                0 => n > 0,
                1 => self.cursor.is_some(),
                _ => true,
            });
            if self.focus == Some(0) {
                let range = self.visible_rows();
                let i = self
                    .cursor
                    .filter(|i| range.contains(i))
                    .unwrap_or_else(|| range.end.saturating_sub(1));
                self.cursor = Some(i);
                self.remembered = Some(self.records[i].1.key.clone());
                self.list.reveal(i, n, self.height);
            }
            return if self.focus.is_some() {
                FOCUS
            } else {
                EventResponse {
                    release_focus: true,
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            };
        }
        let mut response = EventResponse::IGNORED;
        for i in 0..2 {
            let ctx = self.context(i, c);
            let result = self.buttons[i].handle_event(e, &ctx);
            response = response.merge(self.finish(i, result));
        }
        if response.handled {
            return response;
        }
        match *e {
            Event::Scroll { delta_y, pos, .. }
                if self.list.bounds.contains_half_open(pos) && n > 0 =>
            {
                self.pressed = None;
                if self.list.scroll_by(delta_y, n, self.height) {
                    let near_end = self.list.max_scroll(n, self.height) - self.list.scroll
                        <= c.theme.spacing.s1;
                    if self.follow && !near_end {
                        self.set_follow(false);
                        self.scroll_paused = true;
                    } else if self.scroll_paused && near_end {
                        self.set_follow(true);
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            Event::PointerDown {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                self.pressed = self.list.hit(pos, n, self.height);
                if self.pressed.is_some() {
                    self.focus = Some(0);
                    return FOCUS;
                }
            }
            Event::PointerUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                if let Some(i) = self.pressed.take() {
                    if self.list.hit(pos, n, self.height) == Some(i) {
                        self.details(i);
                    }
                    return FOCUS;
                }
            }
            Event::FocusLost => {
                self.pressed = None;
                self.focus = None;
            }
            Event::KeyDown { key, modifiers, .. } if c.is_focused(self.id) && n > 0 => {
                let i = self
                    .cursor
                    .unwrap_or_else(|| self.visible_rows().end.saturating_sub(1));
                let step = (self.list.bounds.height / self.height).max(1.) as usize;
                match key {
                    Key::ArrowUp => self.select(i.saturating_sub(1)),
                    Key::ArrowDown => self.select((i + 1).min(n - 1)),
                    Key::PageUp => self.select(i.saturating_sub(step)),
                    Key::PageDown => self.select((i + step).min(n - 1)),
                    Key::Home => self.select(0),
                    Key::End => self.select(n - 1),
                    Key::Enter | Key::Character(' ') => self.details(i),
                    Key::Character('c') if modifiers.primary() => self
                        .actions
                        .push_back(LogAction::Copy(self.records[i].1.key.clone())),
                    _ => return response,
                }
                return FOCUS;
            }
            _ => {}
        }
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        a: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        for i in 0..2 {
            if self.buttons[i].id() == target {
                let ctx = self.context(i, c);
                let result = self.buttons[i].handle_accessibility_action(target, a, &ctx);
                return self.finish(i, result);
            }
        }
        if let Some(i) = self.visible_rows().find(|i| self.records[*i].0 == target) {
            match a {
                AccessAction::Press => self.details(i),
                AccessAction::Focus => self.select(i),
                _ => return EventResponse::IGNORED,
            }
            return FOCUS;
        }
        crate::widget::keyboard_action(self, target, a, c)
    }
}
