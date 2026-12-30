//! A single-choice trigger and anchored, scrollable listbox.
use super::{Control, caption, caption_size, copy_size, label};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    Insets, Key, LayerEntry, LayerKind, LayerStack, LayoutNode, MouseButton, Point, Rect,
    Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, overlay::popup_area,
    widget::keyboard_action,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// A list that has to scroll covers its trigger rather than show fewer rows than this.
pub(super) const FEWEST_ROWS: usize = 3;

/// Dropdown selection. Lay out the trigger in the normal flow and paint it
/// after siblings. Use [`Self::with_layers`] to share the host dismissal stack.
#[derive(Debug)]
pub struct PickList {
    pub(super) control: Control,
    entrance: super::dialog::Entrance,
    options: Vec<(WidgetId, Rc<str>)>,
    /// The rows are search results, so only the ones on screen are measured.
    results: bool,
    label_width: Cell<Option<(f32, f32)>>,
    selected: Option<usize>,
    active: usize,
    empty_feedback: bool,
    pressed_row: Option<usize>,
    wheel: RowWheel,
    first: usize,
    visible: usize,
    layers: Rc<RefCell<LayerStack>>,
    viewport: Option<Rect>,
    menu: Option<Rect>,
    menu_id: WidgetId,
    placeholder: Option<String>,
    changed: Option<usize>,
    typeahead: super::type_ahead::TypeAhead,
    label: Option<String>,
    quiet: bool,
    icon: Option<crate::IconName>,
}

impl PickList {
    /// Creates a list with its first item selected. Empty lists cannot open.
    #[must_use]
    pub fn new(options: impl IntoIterator<Item = impl Into<String>>) -> Self {
        let options: Vec<_> = options
            .into_iter()
            .map(|s| {
                let label: String = s.into();
                (WidgetId::next(), Rc::from(label))
            })
            .collect();
        Self {
            control: Control::new(),
            entrance: super::dialog::Entrance::settled(),
            label_width: Cell::new(None),
            selected: (!options.is_empty()).then_some(0),
            options,
            results: false,
            active: 0,
            empty_feedback: false,
            pressed_row: None,
            wheel: RowWheel::default(),
            first: 0,
            visible: 0,
            layers: Rc::default(),
            viewport: None,
            menu: None,
            menu_id: WidgetId::next(),
            label: None,
            placeholder: None,
            changed: None,
            typeahead: super::type_ahead::TypeAhead::default(),
            quiet: false,
            icon: None,
        }
    }
    /// Starts with nothing chosen and shows `text` (muted) in the trigger until a row is picked.
    #[must_use]
    pub fn with_placeholder(mut self, text: impl Into<String>) -> Self {
        self.placeholder = Some(text.into());
        self.selected = None;
        self
    }
    /// Replaces every option, clearing the selection and any open popup.
    pub fn set_options(&mut self, options: impl IntoIterator<Item = impl Into<String>>) {
        self.close();
        self.label_width.set(None);
        self.results = false;
        self.options = options
            .into_iter()
            .map(|s| {
                let label: String = s.into();
                (WidgetId::next(), Rc::from(label))
            })
            .collect();
        self.selected = None;
        self.changed = None;
        self.active = 0;
        self.first = 0;
        self.empty_feedback = false;
        self.typeahead.clear();
    }
    /// Takes the row the user committed since the last call (pointer, Enter/Space or
    /// type-ahead). Programmatic [`Self::set_selected`] and re-picking the current row
    /// do not count.
    pub fn take_changed(&mut self) -> Option<usize> {
        self.changed.take()
    }
    /// The keyboard-highlighted row while the popup is open.
    #[must_use]
    pub fn active_index(&self) -> Option<usize> {
        (!self.options.is_empty()).then_some(self.active)
    }
    /// Sets the accessible name, normally the visible label of the field (`"Team"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Hides the idle trigger fill and border for use on a toolbar.
    #[must_use]
    pub fn with_quiet(mut self, quiet: bool) -> Self {
        self.quiet = quiet;
        self
    }
    /// Places a symbol before the selected value.
    #[must_use]
    pub fn with_icon(mut self, icon: crate::IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    // Only the leading edge needs room for the selection dot.
    fn option_insets(ctx: &UiContext<'_>) -> Insets {
        let s = ctx.theme.spacing;
        Insets {
            left: s.s6,
            right: s.s3,
            ..Insets::ZERO
        }
    }
    fn widest_label(&self, ctx: &UiContext<'_>) -> f32 {
        let size = copy_size(ctx);
        if let Some((cached, width)) = self.label_width.get() {
            if cached == size {
                return width;
            }
        }
        let measured = if self.results {
            let first = self.first.min(self.options.len());
            &self.options[first..(first + self.visible).min(self.options.len())]
        } else {
            &self.options[..]
        };
        let width = measured
            .iter()
            .map(|(_, name)| super::card::width(name, size))
            .fold(0_f32, f32::max)
            .ceil();
        self.label_width.set(Some((size, width)));
        width
    }
    fn menu_width(&self, ctx: &UiContext<'_>) -> f32 {
        self.widest_label(ctx) + 2. * ctx.theme.spacing.s1 + Self::option_insets(ctx).horizontal()
    }
    /// Width needed for the longest option, its selection indicator and the trigger.
    #[must_use]
    pub fn preferred_width(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let icon = if self.icon.is_some() { s.s4 + s.s2 } else { 0. };
        let trigger = self.widest_label(ctx) + 2. * s.s3 + s.s5 + icon;
        trigger.max(self.menu_width(ctx)).max(ctx.control_height())
    }
    /// Connects the list to a shared stack before opening.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.close();
        self.layers = layers;
        self
    }
    /// Constrains the menu to the available space above or below the trigger.
    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
    }
    /// Creates a disabled trigger when requested.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.set_disabled(disabled);
        self
    }
    /// Disabling a list dismisses its overlay.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.control.disabled = disabled;
        if disabled {
            self.typeahead.clear();
            self.close();
            self.control.reset();
        }
    }
    /// Returns the chosen option index.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
    /// Chooses an existing option.
    pub fn set_selected(&mut self, index: usize) {
        if index < self.options.len() {
            self.selected = Some(index);
            self.active = index;
            self.reveal();
        }
    }
    /// Whether the listbox is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.menu.is_some()
    }
    /// The listbox's current border box, excluding the trigger.
    #[must_use]
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.menu
    }

    /// Chooses `index` as a user action, recording a change only when it differs.
    fn commit(&mut self, index: usize) {
        if self.selected != Some(index) {
            self.selected = Some(index);
            self.changed = Some(index);
        }
    }

    /// The row that typing one more letter leads to.
    fn type_ahead(&mut self, ch: char, from: usize) -> Option<usize> {
        let options = &self.options;
        self.typeahead
            .find(ch, from, options.len(), |i| &options[i].1)
    }

    fn reveal(&mut self) {
        self.first = self
            .first
            .min(self.active)
            .max((self.active + 1).saturating_sub(self.visible))
            .min(self.options.len().saturating_sub(self.visible));
    }

    fn position(&mut self, ctx: &UiContext<'_>) {
        let r = self.control.bounds;
        let pad = ctx.theme.spacing.s1;
        let gap = ctx.theme.spacing.s2;
        let row = ctx.control_height();
        let spacing = super::option_gap(ctx);
        let desired = (row + spacing) * self.options.len() as f32 - spacing + 2. * pad;
        // Bounds the application set are kept as they are. The window gets a gutter.
        let window = popup_area()
            .filter(|_| self.viewport.is_none())
            .map(|w| w.inset(Insets::all(gap)));
        let area = self.viewport.or(window);
        let rows_in = |space: f32| {
            let rows = ((space - 2. * pad + spacing) / (row + spacing)).floor() as usize;
            self.options.len().min(rows)
        };
        let (above, space) = if let Some(v) = area {
            let top = r.y - v.y - gap;
            let bottom = v.bottom() - r.bottom() - gap;
            let above = desired > bottom && top > bottom;
            (above, if above { top } else { bottom })
        } else {
            (false, desired)
        };
        let mut visible = rows_in(space);
        if let Some(w) = window.filter(|_| visible < FEWEST_ROWS.min(self.options.len())) {
            visible = rows_in(w.height).clamp(1, FEWEST_ROWS);
        }
        self.visible = visible;
        if self.visible == 0 {
            self.close();
            return;
        }
        self.first = self.first.min(self.options.len() - self.visible);
        let h = self.visible as f32 * (row + spacing) - spacing + 2. * pad;
        let y = if above {
            r.y - gap - h
        } else {
            r.bottom() + gap
        };
        let mut menu = Rect::new(r.x, y, r.width.max(self.menu_width(ctx)), h);
        if let Some(w) = window {
            menu.y = menu.y.clamp(w.y, w.y + (w.height - menu.height).max(0.));
        }
        if let Some(v) = area {
            menu.width = menu.width.min(v.width);
            menu.x = menu.x.clamp(v.x, v.x + (v.width - menu.width).max(0.));
        }
        self.menu = Some(menu);
        self.layers.borrow_mut().push(LayerEntry {
            id: self.id(),
            kind: LayerKind::Popover,
            inside_rects: vec![r, menu],
            dismiss_on_escape: true,
            dismiss_on_outside: true,
        });
    }

    fn open(&mut self, ctx: &UiContext<'_>) {
        self.active = self.selected.unwrap_or_default();
        self.position(ctx);
        self.reveal();
    }

    /// Dismisses the listbox without committing the active row.
    pub fn close(&mut self) {
        self.entrance = super::dialog::Entrance::settled();
        self.wheel = RowWheel::default();
        if self.menu.take().is_some() {
            self.layers.borrow_mut().remove(self.id());
        }
        self.pressed_row = None;
    }

    fn rows(&self, ctx: &UiContext<'_>) -> impl Iterator<Item = (usize, Rect)> + use<> {
        let inner = self
            .menu
            .unwrap_or_default()
            .inset(Insets::all(ctx.theme.spacing.s1));
        let h = ctx.control_height();
        let stride = h + super::option_gap(ctx);
        let first = self.first;
        (0..self.visible).map(move |i| {
            (
                first + i,
                Rect::new(inner.x, inner.y + i as f32 * stride, inner.width, h),
            )
        })
    }
    pub(super) fn option_bounds(&self, id: WidgetId, ctx: &UiContext<'_>) -> Option<Rect> {
        self.rows(ctx)
            .find_map(|(i, r)| (self.options[i].0 == id).then_some(r))
    }
    /// Names the marked row of the open list as the place of the keyboard, for a field that keeps
    /// the caret meanwhile. Ask after the field has answered `ime_cursor_rect`.
    pub(super) fn note_active(&self) {
        let row = self.options.get(self.active);
        if let Some((id, _)) = row.filter(|_| self.is_open() && !self.empty_feedback) {
            crate::input::note_editor(*id);
        }
    }
    fn row_at(&self, pos: Point, ctx: &UiContext<'_>) -> Option<usize> {
        if self.empty_feedback {
            return None;
        }
        self.rows(ctx)
            .find(|(_, r)| r.contains_half_open(pos))
            .map(|(i, _)| i)
    }

    fn row_color(&self, i: usize, ctx: &UiContext<'_>) -> crate::Color {
        let p = &ctx.theme.palette;
        if self.pressed_row == Some(i) {
            p.press
        } else if self.selected == Some(i) {
            p.selected
        } else if !self.empty_feedback && self.active == i {
            p.hover
        } else {
            p.surface_overlay
        }
    }

    fn trigger_colors(&self, ctx: &UiContext<'_>) -> (crate::Color, crate::Color) {
        let p = &ctx.theme.palette;
        if self.control.disabled {
            (p.muted, p.bg)
        } else if self.control.pressed {
            (p.text, p.press)
        } else if self.control.hovered {
            (p.text, p.hover)
        } else {
            (p.text, p.surface_control)
        }
    }
}

impl PickList {
    /// Type-ahead while the popup is open moves the highlighted row.
    fn type_ahead_open(&mut self, ch: char) -> EventResponse {
        if let Some(i) = self.type_ahead(ch, self.active) {
            self.active = i;
            self.reveal();
        }
        EventResponse {
            request_tick: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    pub(super) fn show_results(
        &mut self,
        id: WidgetId,
        bounds: Rect,
        options: Vec<(WidgetId, Rc<str>)>,
        ctx: &UiContext<'_>,
    ) {
        self.control.id = id;
        self.control.bounds = bounds;
        self.empty_feedback = options.is_empty();
        self.results = true;
        self.label_width.set(None);
        self.options = options;
        if self.empty_feedback {
            self.options.push((WidgetId::next(), "No matches".into()));
        }
        self.first = 0;
        self.pressed_row = None;
        self.wheel = RowWheel::default();
        self.selected = None;
        self.open(ctx);
    }
    pub(super) fn top(&self) -> bool {
        self.layers.borrow().top_interactive() == Some(self.id())
    }
    pub(super) fn paint_options(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if let Some(menu) = self.menu {
            if ctx.theme.motion.is_lively() {
                self.entrance
                    .paint_popup(c, self.control.bounds, menu, ctx, |c, _| {
                        self.paint_popup(c, ctx)
                    });
            } else {
                self.paint_popup(c, ctx)
            }
        }
    }
    pub(super) fn paint_popup(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let size = copy_size(ctx);
        if let Some(menu) = self.menu {
            let radii = CornerRadii::all(t.radii.lg);
            c.draw_elevation_shadow(menu, radii, 3, t.mode);
            c.fill_rounded_rect(menu, radii, p.surface_overlay);
            c.stroke_rounded_rect(menu, radii, t.border_width(), p.border);
            let insets = Self::option_insets(ctx);
            // Of all options, so that the letters stay the same while the list scrolls.
            let room = self.rows(ctx).next().unwrap_or_default().1.inset(insets);
            let names = self.options.iter().map(|(_, name)| (&**name, room.width));
            let size = caption_size(names, size, FontWeight::Medium, t);
            for (i, row) in self.rows(ctx) {
                let radius = radii.inner(s.s1);
                c.fill_rounded_rect(row, radius, self.row_color(i, ctx));
                if !self.empty_feedback && self.active == i {
                    c.stroke_rounded_rect(row, radius, t.border_width(), p.muted);
                    c.mark_focus(row);
                }
                if self.selected == Some(i) {
                    c.fill_circle(Point::new(row.x + s.s3, row.center().y), s.s1, p.accent_ink);
                }
                label(
                    c,
                    row.inset(insets),
                    &self.options[i].1,
                    size,
                    p.text,
                    false,
                );
            }
        }
    }
}
impl Drop for PickList {
    fn drop(&mut self) {
        self.close();
    }
}

impl Widget for PickList {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn wants_tick(&self) -> bool {
        self.typeahead.is_active()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(ctx.theme.spacing.s8 * 6., ctx.control_height()))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        if self.is_open() && self.top() {
            self.position(ctx);
        }
        let (fg, bg) = self.trigger_colors(ctx);
        let mut trigger = Semantics::new(AccessRole::ComboBox)
            .named(self.label.as_deref().unwrap_or("Select an option"))
            .expanded(self.is_open())
            .disabled(self.control.disabled)
            .read_only(true);
        if let Some((_, text)) = self.selected.and_then(|i| self.options.get(i)) {
            trigger = trigger.with_text_value(text.to_string());
        }
        let mut node = LayoutNode::new(self.id(), "PickList", WidgetRole::Control, r)
            .with_semantics(trigger)
            .with_interactive(!self.control.disabled)
            .with_contrast(fg, bg, false);
        if let Some(menu) = self.menu {
            let children = self
                .rows(ctx)
                .map(|(i, row)| {
                    let (id, text) = &self.options[i];
                    let mut row_semantics = Semantics::new(if self.empty_feedback {
                        AccessRole::StaticText
                    } else {
                        AccessRole::ListBoxOption
                    })
                    .named(text.to_string())
                    .selected(self.selected == Some(i));
                    if !self.empty_feedback {
                        row_semantics = row_semantics.with_place(i + 1, self.options.len());
                    }
                    LayoutNode::new(
                        *id,
                        &**text,
                        if self.empty_feedback {
                            WidgetRole::Text
                        } else {
                            WidgetRole::Control
                        },
                        row,
                    )
                    .with_semantics(row_semantics)
                    .with_contrast(
                        ctx.theme.palette.text,
                        self.row_color(i, ctx),
                        false,
                    )
                })
                .collect();
            node.children.push(
                LayoutNode::new(self.menu_id, "Listbox", WidgetRole::Overlay, menu)
                    .with_semantics(Semantics::new(AccessRole::ListBox).named("Options"))
                    .with_children(children),
            );
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.control.visual(ctx);
        let s = t.spacing;
        let (ink, fill) = self.trigger_colors(ctx);
        self.control.focus(c, ctx);
        let radii = CornerRadii::all(t.radii.control());
        if !self.quiet || self.control.hovered || self.control.pressed {
            c.fill_rounded_rect(r, radii, fill);
            if !self.quiet {
                c.stroke_rounded_rect(
                    r,
                    radii,
                    t.border_width(),
                    if self.control.disabled {
                        p.border_subtle
                    } else {
                        p.field_border(self.control.hovered)
                    },
                );
            }
        }
        let size = copy_size(ctx);
        if let Some(i) = self.selected {
            let mut text = r.inset(Insets::symmetric(s.s3, 0.));
            if let Some(icon) = self.icon {
                let side = s.s4;
                super::icon::symbol(
                    c,
                    Rect::new(text.x, r.center().y - side * 0.5, side, side),
                    icon,
                    ink,
                    ctx,
                );
                text.x += side + s.s2;
                text.width -= side + s.s2;
            }
            text.width = (text.width - s.s5).max(0.);
            caption(c, text, &self.options[i].1, size, ink, false, t);
        } else if let Some(hint) = &self.placeholder {
            let mut text = r.inset(Insets::symmetric(s.s3, 0.));
            text.width = (text.width - s.s5).max(0.);
            caption(c, text, hint, size, p.muted, false, t);
        }
        let x = r.right() - s.s4;
        let y = r.center().y;
        let dy = if self.is_open() { -s.s0_5 } else { s.s0_5 };
        for dx in [-s.s1, s.s1] {
            c.draw_line(
                Point::new(x + dx, y - dy),
                Point::new(x, y + dy),
                t.focus_width,
                ink,
            );
        }
        self.paint_options(c, ctx);
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let key = match action {
            AccessAction::Expand if target == self.id() && !self.is_open() => Some(Key::ArrowDown),
            AccessAction::Collapse if target == self.id() && self.is_open() => Some(Key::Escape),
            _ => None,
        };
        match key {
            Some(key) => {
                let focused = UiContext {
                    focused: Some(target),
                    ..*ctx
                };
                let mut response = self.handle_event(
                    &Event::KeyDown {
                        keypad: false,
                        key,
                        modifiers: crate::Modifiers::default(),
                    },
                    &focused,
                );
                response.request_focus |= response.handled;
                response
            }
            None => keyboard_action(self, target, action, ctx),
        }
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let open = self.is_open();
        let response = self.input(event, ctx);
        if !self.is_open() {
            return response;
        }
        if !ctx.theme.motion.is_lively() || matches!(event, Event::KeyDown { .. }) {
            self.entrance = super::dialog::Entrance::settled();
            return response;
        }
        if !open && matches!(event, Event::PointerUp { .. }) {
            self.entrance = super::dialog::Entrance::start(crate::Pace::Normal)
        }
        response.merge(self.entrance.advance(event, ctx))
    }
}
impl PickList {
    fn input(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.control.disabled || self.options.is_empty() {
            return EventResponse::IGNORED;
        }
        if let Event::Tick { dt_ms } = event {
            return self.typeahead.tick(*dt_ms);
        }
        if matches!(event, Event::KeyDown { key, .. } if !matches!(key, Key::Character(_))) {
            self.typeahead.clear();
        }
        if let Some(menu) = self.menu {
            if !self.top() {
                return EventResponse::IGNORED;
            }
            match event {
                Event::FocusLost => {
                    self.close();
                    self.control.reset();
                    return EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                }
                Event::KeyDown { key, .. } => {
                    let last = self.options.len() - 1;
                    match key {
                        Key::Escape if self.layers.borrow().handle_escape() == Some(self.id()) => {
                            self.close()
                        }
                        Key::Tab => {
                            self.close();
                            return EventResponse {
                                needs_repaint: true,
                                ..EventResponse::IGNORED
                            };
                        }
                        Key::ArrowUp => self.active = self.active.saturating_sub(1),
                        Key::ArrowDown => self.active = (self.active + 1).min(last),
                        Key::Home => self.active = 0,
                        Key::End => self.active = last,
                        Key::Character(' ') if self.typeahead.is_active() => {
                            return self.type_ahead_open(' ');
                        }
                        Key::Enter | Key::Character(' ') => {
                            if self.empty_feedback {
                                return EventResponse::HANDLED_REPAINT;
                            }
                            self.commit(self.active);
                            self.close();
                        }
                        Key::Character(ch) if !self.empty_feedback => {
                            if let Some(ch) = self.typeahead.letter(event).filter(|c| c == ch) {
                                return self.type_ahead_open(ch);
                            }
                            return EventResponse::IGNORED;
                        }
                        _ => return EventResponse::IGNORED,
                    }
                    self.reveal();
                    return EventResponse::HANDLED_REPAINT;
                }
                Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    ..
                } => {
                    let (dismiss, consume) = self.layers.borrow().handle_pointer_down(*pos);
                    if dismiss == Some(self.id()) {
                        self.close();
                        return EventResponse {
                            handled: consume,
                            release_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        };
                    }
                    if menu.contains_half_open(*pos) {
                        self.pressed_row = self.row_at(*pos, ctx);
                        return EventResponse::HANDLED_REPAINT;
                    }
                }
                Event::PointerMove(pos) if menu.contains_half_open(*pos) => {
                    if let Some(i) = self.row_at(*pos, ctx) {
                        self.active = i;
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
                Event::PointerUp {
                    pos,
                    button: MouseButton::Left,
                    ..
                } if self.pressed_row.is_some() => {
                    if self.pressed_row == self.row_at(*pos, ctx) {
                        if let Some(row) = self.pressed_row {
                            self.commit(row);
                        }
                        self.close();
                    }
                    self.pressed_row = None;
                    return EventResponse::HANDLED_REPAINT;
                }
                Event::Scroll {
                    pos,
                    delta_x,
                    delta_y,
                    ..
                } if menu.contains_half_open(*pos) => {
                    let Some(steps) = self.wheel.steps(*delta_x, *delta_y, ctx) else {
                        return EventResponse::IGNORED;
                    };
                    let next = self
                        .first
                        .saturating_add_signed(steps)
                        .min(self.options.len() - self.visible);
                    if self.first != next {
                        self.first = next;
                        self.pressed_row = None;
                        return EventResponse::HANDLED_REPAINT;
                    }
                    return EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    };
                }
                _ => {}
            }
        } else if ctx.is_focused(self.id())
            && matches!(
                event,
                Event::KeyDown {
                    key: Key::ArrowDown | Key::ArrowUp,
                    ..
                }
            )
        {
            self.open(ctx);
            return EventResponse::HANDLED_REPAINT;
        } else if let Some(ch) =
            (self.typeahead.letter(event)).filter(|_| ctx.is_focused(self.id()))
        {
            let from = self.selected.unwrap_or(self.options.len() - 1);
            return match self.type_ahead(ch, from) {
                Some(i) => {
                    self.commit(i);
                    self.active = i;
                    EventResponse {
                        request_tick: true,
                        ..EventResponse::HANDLED_REPAINT
                    }
                }
                None => EventResponse {
                    request_tick: true,
                    handled: true,
                    ..EventResponse::IGNORED
                },
            };
        }
        let (resp, activated) = self.control.interact(event, ctx);
        if activated {
            if self.is_open() {
                self.close();
            } else {
                self.open(ctx);
            }
        }
        resp
    }
}

/// Keep sub-row motion in logical pixels, independently of keyboard focus.
#[derive(Default, Debug)]
pub(super) struct RowWheel(f64);
impl RowWheel {
    pub(super) fn steps(&mut self, x: f32, y: f32, ctx: &UiContext<'_>) -> Option<isize> {
        if !x.is_finite() || !y.is_finite() || y == 0. || x.abs() > y.abs() {
            return None;
        }
        if self.0.signum() != f64::from(y).signum() {
            self.0 = 0.;
        }
        self.0 += f64::from(y);
        let stride = f64::from(ctx.control_height() + super::row_gap(ctx));
        let rows = (self.0 / stride).trunc();
        self.0 %= stride;
        Some(rows as isize)
    }
}
