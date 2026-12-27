//! Editable local time with a list of nearby times.
use super::{Control, icon::draw_icon};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, Event, EventResponse, FontWeight, IconName,
    Insets, Key, LayerStack, LayoutNode, PickList, Rect, Semantics, Size, TextBox, UiContext,
    Widget, WidgetId, WidgetRole, font, locale::Formats,
};
use std::{cell::RefCell, rc::Rc};

/// A local clock field. No date, UTC offset or daylight saving policy is implied.
pub struct TimeField {
    group: WidgetId,
    field: TextBox,
    button: Control,
    popup: PickList,
    formats: Formats,
    step: u16,
    time: Option<u16>,
    commit: Option<u16>,
    bounds: Rect,
    viewport: Option<Rect>,
    /// Up and Down go through the list, until another key moves the caret.
    in_list: bool,
}
impl TimeField {
    /// Build a blank clock with quarter-hour suggestions.
    #[must_use]
    pub fn new(formats: Formats) -> Self {
        Self {
            group: WidgetId::next(),
            field: TextBox::new().with_label("Time"),
            button: Control::new(),
            popup: PickList::new(Vec::<String>::new()),
            formats,
            step: 15,
            time: None,
            commit: None,
            bounds: Rect::ZERO,
            viewport: None,
            in_list: false,
        }
    }
    /// Name the input, for example "Start time".
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.field = self.field.with_label(label);
        self
    }
    /// Suggest multiples of this many minutes. Zero becomes one.
    #[must_use]
    pub fn with_step(mut self, step: u16) -> Self {
        self.popup.close();
        self.step = step.max(1);
        self
    }
    /// Share the host's popover dismissal stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.popup = self.popup.with_layers(layers);
        self
    }
    /// Restrict the list to a pane within the window.
    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport)
    }
    /// Set minutes after local midnight. Values outside the day are rejected.
    pub fn set_time(&mut self, minute: u16) -> bool {
        if minute >= 1440 {
            return false;
        }
        self.time = Some(minute);
        self.commit = None;
        self.reset();
        true
    }
    /// Last valid time, in minutes since midnight.
    pub fn time(&self) -> Option<u16> {
        self.time
    }
    /// Current text, including unfinished input.
    pub fn draft(&self) -> &str {
        self.field.value()
    }
    /// True after a failed commit or blur.
    pub fn is_invalid(&self) -> bool {
        self.field.is_error()
    }
    /// Consume the latest valid user commit.
    pub fn take_commit(&mut self) -> Option<u16> {
        self.commit.take()
    }
    /// Whether suggestions are visible.
    pub fn is_open(&self) -> bool {
        self.popup.is_open()
    }
    /// Currently highlighted suggestion, in local minutes.
    pub fn active_time(&self) -> Option<u16> {
        self.popup
            .active_index()
            .filter(|_| self.is_open())
            .map(|i| i as u16 * self.step)
    }
    /// Rectangle occupied by the suggestions.
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.popup.overlay_bounds()
    }
    fn reset(&mut self) {
        self.popup.close();
        self.field.set_error(false);
        self.field.set_value(
            self.time
                .map(|m| self.formats.minutes(m))
                .unwrap_or_default(),
        );
    }
    fn parsed(&self) -> Option<u16> {
        let (h, m) = Formats::parse_time(self.draft())?;
        Some(u16::from(h) * 60 + u16::from(m))
    }
    fn accept(&mut self, minute: Option<u16>) {
        if let Some(m) = minute {
            self.set_time(m);
            self.commit = Some(m)
        } else {
            self.field.set_error(true)
        }
    }
    fn edit(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.in_list &= !matches!(event, Event::KeyDown { .. });
        let revision = self.field.revision();
        let response = self.field.handle_event(event, ctx);
        if self.field.revision() != revision || self.field.composition().is_some() {
            self.popup.close();
            self.field.set_error(false);
        }
        response
    }
    fn blur(&mut self) {
        self.popup.close();
        if (!self.draft().is_empty() || self.time.is_some())
            && self
                .time
                .is_none_or(|m| self.formats.minutes(m) != self.draft())
        {
            self.accept(self.parsed())
        }
    }
    fn place(&mut self, ctx: &UiContext<'_>) {
        let r = self.bounds;
        let gap = ctx.theme.spacing.s2;
        let height = ctx.theme.control_heights.touch * 5.;
        let viewport = self
            .viewport
            .or_else(crate::overlay::popup_area)
            .unwrap_or(Rect::new(r.x, r.y, r.width, r.height + gap + height));
        let y = (r.y - gap - height).max(viewport.y);
        let bottom = (r.bottom() + gap + height).min(viewport.bottom());
        self.popup
            .set_viewport(Rect::new(viewport.x, y, viewport.width, bottom - y));
    }
    fn toggle(&mut self, ctx: &UiContext<'_>) {
        if self.is_open() {
            self.popup.close();
            return;
        }
        self.place(ctx);
        let current = self.parsed().or(self.time).unwrap_or(0);
        let options: Vec<_> = (0..1440)
            .step_by(self.step as usize)
            .map(|m| (WidgetId::next(), Rc::from(self.formats.minutes(m))))
            .collect();
        let nearest = ((usize::from(current) + usize::from(self.step) / 2)
            / usize::from(self.step))
        .min(options.len() - 1);
        self.popup
            .show_results(self.id(), self.bounds, options, ctx);
        self.popup.set_selected(nearest);
        self.in_list = true
    }
}
impl Widget for TimeField {
    fn id(&self) -> WidgetId {
        self.field.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let size = super::copy_size(ctx);
        let longest = [0, 600, 720, 1200, 1320]
            .map(|m| {
                let text = self.formats.minutes(m);
                font::measure_text(&text, size, FontWeight::Regular).width
            })
            .into_iter()
            .fold(0., f32::max);
        // The caret stands behind the last letter.
        let field = longest.ceil() + s.s3 * 2. + s.s1;
        let width = field + s.touch_gap + ctx.control_height();
        c.constrain(Size::new(width.max(s.s8 * 5.), ctx.control_height()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let h = ctx.control_height().min(r.height);
        self.bounds = Rect { height: h, ..r };
        self.button.bounds = Rect::new(r.right() - h, r.y, h, h);
        let input = Rect::new(r.x, r.y, r.width - h - ctx.theme.spacing.touch_gap, h);
        let mut root = LayoutNode::new(self.group, "Local time", WidgetRole::Container, r);
        root.children.push(self.field.layout(input, ctx));
        root.children.push(
            LayoutNode::new(
                self.button.id,
                "Choose time",
                WidgetRole::Control,
                self.button.bounds,
            )
            .with_semantics(
                Semantics::new(AccessRole::Button)
                    .named("Choose time")
                    .expanded(self.is_open()),
            ),
        );
        if self.is_open() {
            self.place(ctx);
            if let Some(menu) = self.popup.layout(self.bounds, ctx).children.pop() {
                root.children.push(menu)
            }
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.field.paint(c, ctx);
        let t = ctx.theme;
        let p = &t.palette;
        let b = &self.button;
        super::DatePicker::paint_button(c, b, ctx);
        let pad = (b.bounds.width - t.spacing.s4) / 2.;
        draw_icon(
            c,
            b.bounds.inset(Insets::all(pad)),
            IconName::Clock,
            t.input_border_width(),
            p.text,
        );
        self.popup.paint_popup(c, ctx)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let caret = self.field.ime_cursor_rect(ctx)?;
        // The reader follows the arrows through the list while the caret stays in the field.
        if self.in_list {
            self.popup.note_active();
        }
        Some(caret)
    }
    fn wants_tick(&self) -> bool {
        self.field.wants_tick() || self.popup.wants_tick()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let focus = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        if self.is_open() && !self.popup.top() {
            return EventResponse::IGNORED;
        }
        if let Some(menu) = self.overlay_bounds() {
            let route = match *e {
                Event::KeyDown {
                    key: Key::ArrowUp | Key::ArrowDown | Key::Enter | Key::Escape,
                    ..
                } => true,
                Event::PointerDown { pos, .. } => !self.bounds.contains_half_open(pos),
                Event::PointerUp { .. } => !self.button.pressed,
                Event::Scroll { pos, .. } | Event::PointerMove(pos) => menu.contains_half_open(pos),
                _ => false,
            };
            if route {
                let response = self.popup.handle_event(e, ctx);
                self.in_list |= matches!(e, Event::KeyDown { .. });
                if !self.is_open() {
                    match e {
                        Event::KeyDown {
                            key: Key::Enter, ..
                        }
                        | Event::PointerUp { .. } => {
                            self.accept(self.popup.selected().map(|i| i as u16 * self.step));
                            return focus;
                        }
                        Event::PointerDown { .. } => self.blur(),
                        _ => {}
                    }
                }
                if response.handled || !self.is_open() {
                    return response;
                }
            }
        }
        match *e {
            Event::FocusLost | Event::KeyDown { key: Key::Tab, .. }
                if ctx.is_focused(self.id()) =>
            {
                self.blur()
            }
            Event::PointerDown { pos, .. }
                if !self.bounds.contains_half_open(pos) && ctx.is_focused(self.id()) =>
            {
                self.blur()
            }
            Event::KeyDown { key, .. }
                if ctx.is_focused(self.id()) && self.field.composition().is_none() =>
            {
                match key {
                    Key::ArrowDown | Key::ArrowUp => self.toggle(ctx),
                    Key::Enter => self.accept(self.parsed()),
                    Key::Escape
                        if self.is_invalid()
                            || self.draft()
                                != self
                                    .time
                                    .map(|m| self.formats.minutes(m))
                                    .unwrap_or_default() =>
                    {
                        self.reset()
                    }
                    _ => return self.edit(e, ctx),
                }
                return focus;
            }
            _ => {}
        }
        let (response, clicked) = self.button.handle(e, ctx);
        if clicked {
            self.toggle(ctx);
            return focus;
        }
        if response.handled {
            return response;
        }
        self.edit(e, ctx).merge(response)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.is_open() && !self.popup.top() {
            return EventResponse::IGNORED;
        }
        if id == self.button.id && matches!(action, AccessAction::Press) {
            self.toggle(ctx);
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        if self.is_open() && matches!(action, AccessAction::Press) {
            if let Some(row) = self.popup.option_bounds(id, ctx) {
                return crate::widget::pointer_action(self, row.center(), ctx);
            }
        }
        let response = self.field.handle_accessibility_action(id, action, ctx);
        if response.handled && matches!(action, AccessAction::SetValueText(_)) {
            self.popup.close();
            self.field.set_error(false);
        }
        response
    }
}
