//! Routed form content in the standard dialog frame.
use super::*;
use crate::{AccessAction, Container, Scrollable};

/// What a dialog shows between its title and its lower edge.
enum Page {
    /// Scrolls as one page above the buttons.
    Form(Box<Scrollable<Container<Box<dyn Widget>>>>),
    /// Has all the room, scrolls itself and needs no buttons.
    Whole(Container<Box<dyn Widget>>),
}
impl Page {
    fn focus_content(&mut self) {
        if let Self::Form(page) = self {
            page.focus_content();
        }
    }
    fn pad(&mut self, room: Insets) {
        match self {
            Self::Form(page) => page.child.spec.padding = room,
            Self::Whole(page) => page.spec.padding = room,
        }
    }
}
impl std::ops::Deref for Page {
    type Target = dyn Widget;
    fn deref(&self) -> &Self::Target {
        match self {
            Self::Form(page) => &**page,
            Self::Whole(page) => page,
        }
    }
}
impl std::ops::DerefMut for Page {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self {
            Self::Form(page) => &mut **page,
            Self::Whole(page) => page,
        }
    }
}

pub(super) struct Form {
    page: Page,
    pub(super) fitted: bool,
    first: Option<WidgetId>,
    fresh: bool,
    editing: bool,
}

impl Form {
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: self.editing.then(|| self.page.id()),
            ..*c
        }
    }
    pub(super) fn measure(&mut self, width: f32, c: &UiContext<'_>) -> f32 {
        let inset = c.theme.focus_offset + c.theme.focus_width;
        let width = if self.fitted {
            width + 2. * inset
        } else {
            width
        };
        self.page.pad(Insets::all(inset));
        self.page
            .measure(Constraints::loose(Size::new(width, f32::INFINITY)), c)
            .height
    }
    pub(super) fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        // The bar stands in the margin of the panel, beside the fields and not over them.
        let (s, inset) = (c.theme.spacing, c.theme.focus_offset + c.theme.focus_width);
        let mut room = Insets::all(inset);
        let mut r = r;
        if self.fitted {
            r.x -= inset;
            r.width += 2. * inset;
        }
        if matches!(self.page, Page::Form(_)) {
            room.right += s.s3;
            r.width += s.s3;
        }
        self.page.pad(room);
        let ctx = self.context(c);
        let mut node = self.page.layout(r, &ctx);
        if std::mem::take(&mut self.fresh) {
            self.editing = true;
            self.page.focus_content();
            let ctx = self.context(c);
            if let Some(id) = self.first {
                self.page
                    .handle_accessibility_action(id, &AccessAction::Focus, &ctx);
                self.page
                    .handle_accessibility_action(id, &AccessAction::ScrollIntoView, &ctx);
            } else {
                self.page.handle_event(
                    &Event::KeyDown {
                        key: Key::Tab,
                        modifiers: Default::default(),
                        keypad: false,
                    },
                    &ctx,
                );
            }
            node = self.page.layout(r, &ctx);
        }
        node
    }
    pub(super) fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.page.paint(canvas, &self.context(c))
    }
    pub(super) fn ticking(&self) -> bool {
        self.page.wants_tick()
    }
    pub(super) fn caret(&self, c: &UiContext<'_>) -> Option<Rect> {
        if !self.editing {
            return None;
        }
        self.page.ime_cursor_rect(&self.context(c))
    }
    pub(super) fn reset(&mut self) {
        self.fresh = true;
        self.editing = true;
    }
    fn leave(&mut self, c: &UiContext<'_>) {
        if self.editing {
            self.editing = false;
            self.page.handle_event(&Event::FocusLost, c);
        }
    }
}

impl Dialog {
    /// Replaces body text with one vertically scrolling form. Pass a field id for
    /// initial focus, or None to enter in Tab order. Keep handles with [crate::shared].
    /// Confirm and Cancel report an intent without closing. After validation, close
    /// explicitly with [Self::close] or [crate::WindowRoot::close_dialog].
    /// A dirty dismissal asks for confirmation first. Discard closes immediately.
    #[must_use]
    pub fn with_form(mut self, body: impl Widget + 'static, first: Option<WidgetId>) -> Self {
        self.body.clear();
        self.form = Some(Form {
            fitted: false,
            page: Page::Form(Box::new(Scrollable::new(Container::new(Box::new(body))))),
            first,
            fresh: true,
            editing: true,
        });
        self
    }
    /// Fits a dialog or phone sheet to its content, with no standard action bar.
    /// Supply your own actions and close the dialog when one is chosen. The content
    /// lines up with the title and scrolls when there is too little height.
    #[must_use]
    pub fn with_fitted_content(self, body: impl Widget + 'static, first: Option<WidgetId>) -> Self {
        let mut dialog = self.with_form(body, first);
        if let Some(form) = &mut dialog.form {
            form.fitted = true;
        }
        dialog
    }

    /// Fills the dialog with content that scrolls itself, as a search field above its results. There
    /// are no buttons below: the cross, Escape and a press outside close it. It is as high as
    /// [`Self::with_body_height`] asks for, on a phone as high as the window. `first` is the field
    /// that gets the keyboard, or None for the first one.
    #[must_use]
    pub fn with_content(mut self, content: impl Widget + 'static, first: Option<WidgetId>) -> Self {
        self.body.clear();
        self.form = Some(Form {
            fitted: false,
            page: Page::Whole(Container::new(Box::new(content) as Box<dyn Widget>).with_fill()),
            first,
            fresh: true,
            editing: true,
        });
        self.relabel();
        self
    }
    /// Whether there are no buttons below.
    pub(super) fn bare(&self) -> bool {
        let whole = |f: &Form| f.fitted || matches!(f.page, Page::Whole(_));
        !self.guarding && self.form.as_ref().is_some_and(whole)
    }
    pub(super) fn editing(&self) -> bool {
        !self.guarding && self.form.as_ref().is_some_and(|f| f.editing)
    }
    pub(super) fn form_event(&mut self, e: &Event, c: &UiContext<'_>) -> Option<EventResponse> {
        if self.guarding {
            return None;
        }
        let covered = !self.layer.top();
        let bare = self.bare();
        let form = self.form.as_mut()?;
        let tab = match e {
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } => Some(modifiers.shift),
            _ => None,
        };
        if let Some(back) = tab {
            if !form.editing {
                if !bare && ((back && self.active != 0) || (!back && self.active != 2)) {
                    return None;
                }
                form.editing = true;
                form.page.focus_content();
                let ctx = form.context(c);
                form.page.handle_event(e, &ctx);
                return Some(EventResponse::HANDLED_REPAINT);
            }
        }
        if !form.editing
            && matches!(
                e,
                Event::KeyDown { .. } | Event::KeyUp { .. } | Event::Ime(_) | Event::TextInput(_)
            )
        {
            return None;
        }
        let ctx = form.context(c);
        let mut result = form.page.handle_event(e, &ctx);
        if result.request_focus {
            form.editing = true
        }
        // Escape releasing an ordinary field also dismisses the form. A popup
        // or an active composition consumes Escape without dismissing its parent.
        if !covered
            && result.release_focus
            && matches!(
                e,
                Event::KeyDown {
                    key: Key::Escape,
                    ..
                }
            )
        {
            form.leave(c);
            return None;
        }
        if covered || result.handled {
            result.release_focus = false;
            return Some(result);
        }
        if let Some(back) = tab {
            form.leave(c);
            self.active = if back || bare { 2 } else { 0 };
            return Some(EventResponse::HANDLED_REPAINT);
        }
        if matches!(e, Event::PointerDown { .. }) {
            form.leave(c);
        }
        if form.editing && matches!(e,Event::KeyDown{key,..} if *key!=Key::Escape) {
            return Some(result);
        }
        if matches!(
            e,
            Event::Tick { .. } | Event::FocusLost | Event::FocusGained | Event::Resize(_)
        ) {
            return Some(result);
        }
        None
    }
    pub(super) fn form_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if !self.open {
            return EventResponse::IGNORED;
        }
        if let Some(index) = self
            .buttons_shown()
            .find(|&i| self.actions[i].id() == target)
        {
            if !self.layer.top() || !matches!(action, AccessAction::Focus | AccessAction::Press) {
                return EventResponse::IGNORED;
            }
            if let Some(form) = &mut self.form {
                form.leave(c);
            }
            self.active = index;
            if matches!(action, AccessAction::Press) {
                self.choose(index, c);
            }
            return EventResponse {
                request_focus: self.open,
                release_focus: !self.open,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        if !self.guarding {
            if let Some(form) = &mut self.form {
                let ctx = form.context(c);
                let result = form.page.handle_accessibility_action(target, action, &ctx);
                if result.request_focus {
                    form.editing = true;
                }
                return result;
            }
        }
        crate::widget::keyboard_action(self, target, action, c)
    }
}
