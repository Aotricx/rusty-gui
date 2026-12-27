//! The outermost widget of an application window.
use super::{dialog::Dialog, dialog::DialogResult, scrollable::Scrollable, themer::effective};
use crate::{
    AccessAction, Canvas, Constraints, Event, EventResponse, Insets, Key, LayoutNode, Point, Rect,
    Size, Theme, UiContext, Widget, WidgetId, WidgetRole,
    overlay::{safe_area, window_viewport},
};
use std::collections::VecDeque;

/// Wider than anything a phone draws over a window.
const BEYOND: f32 = 1000.;
/// Narrower than this a window is laid out for a finger. The widest phones have 480 upright, and a
/// small window on a desktop keeps targets for a mouse.
const PHONE: f32 = 500.;

/// The room between the edge of a window and its content.
pub(super) fn window_margin(c: &UiContext<'_>) -> f32 {
    let spacing = c.theme.spacing;
    if c.compact { spacing.s4 } else { spacing.s6 }
}

type React<W> = Box<dyn FnMut(&mut WindowRoot<W>, &Event)>;

/// The root of a window: put the content in, and say in one place what happens.
///
/// It does what every window needs around its content:
///
/// - paints the background of its theme over the whole window, with a margin around the content
/// - hands the keyboard on, so Tab goes through all controls and round again
/// - turns to targets for a finger while the window is as narrow as a phone
/// - shows dialogs above everything, keeps the keyboard in them and gives it back afterwards
///
/// [`Self::on_event`] runs after the content handled an event. Ask the widgets there what the
/// person did, and change them. What it changes is painted at once.
///
/// ```no_run
/// use rusty_gui::prelude::*;
///
/// fn main() -> Result<(), String> {
///     let name = shared(TextBox::new());
///     let greet = shared(Button::new("Say hello"));
///     let status = shared(Text::new("Who is there?"));
///     let page = Column::new()
///         .push(FormRow::new("Your name", name.clone()))
///         .push(greet.clone())
///         .push(status.clone());
///     let screen = WindowRoot::new(page).on_event(move |_, _| {
///         if greet.borrow_mut().was_clicked() {
///             let words = format!("Hello, {}!", name.borrow().value());
///             status.borrow_mut().set_text(words);
///         }
///     });
///     run_window(WindowConfig::desktop("Hello", 480, 260, Theme::default_dark()), screen)
/// }
/// ```
///
/// Use it once, as the root. For a part with a theme of its own there is
/// [`Themer`](crate::Themer), and [`ToastStack`](crate::ToastStack) shows messages around the
/// content.
pub struct WindowRoot<W> {
    /// The content.
    pub child: W,
    id: WidgetId,
    theme: Option<Theme>,
    margin: Option<f32>,
    window: Rect,
    react: Option<React<W>>,
    dialog: Option<(String, Dialog)>,
    /// The dialog was not on the screen yet.
    fresh: bool,
    answers: VecDeque<(String, DialogResult)>,
    repaint: bool,
    tick: bool,
    focus: Option<WidgetId>,
    taken: bool,
}

impl<W: Widget> WindowRoot<Scrollable<W>> {
    /// Shows a page that scrolls as a whole once it is longer than the window.
    ///
    /// The margin scrolls along and the bar stands at the edge of the window, so nothing of the
    /// page lies below it. A list or a table that fills the window scrolls by itself: give that to
    /// [`Self::new`].
    ///
    /// ```
    /// use rusty_gui::prelude::*;
    ///
    /// let page = Column::new().push(PageHeader::new("Settings"));
    /// let screen: WindowRoot<Scrollable<Column>> = WindowRoot::scrolling(page);
    /// # drop(screen);
    /// ```
    pub fn scrolling(page: W) -> Self {
        Self::new(Scrollable::page(page)).with_margin(0.)
    }
}

impl<W: Widget> WindowRoot<W> {
    /// Shows `child` in the theme of the window.
    pub fn new(child: W) -> Self {
        Self {
            child,
            id: WidgetId::next(),
            theme: None,
            margin: None,
            window: Rect::ZERO,
            react: None,
            dialog: None,
            fresh: false,
            answers: VecDeque::new(),
            repaint: false,
            tick: false,
            focus: None,
            taken: false,
        }
    }
    /// Runs `react` after each event, once the content has handled it. Clicks of assistive
    /// technology arrive as [`Event::Wake`].
    #[must_use]
    pub fn on_event(mut self, react: impl FnMut(&mut Self, &Event) + 'static) -> Self {
        self.react = Some(Box::new(react));
        self
    }
    /// Sets the room between the edge of the window and the content. With zero a
    /// [`Scrollable`](crate::Scrollable) or a list reaches the edge.
    #[must_use]
    pub fn with_margin(mut self, margin: f32) -> Self {
        self.margin = Some(margin.max(0.));
        self
    }
    /// Starts with a theme of its own.
    #[must_use]
    pub fn with_theme(mut self, theme: Theme) -> Self {
        self.set_theme(theme);
        self
    }
    /// Changes the theme of the whole window, as when a person switches to dark.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = Some(theme);
        self.repaint = true;
    }
    /// The theme set here, or `None` while the one of the window applies.
    pub fn theme(&self) -> Option<&Theme> {
        self.theme.as_ref()
    }
    /// Shows a dialog over the content. `name` tells its answer apart from others in
    /// [`Self::take_answer`]. A dialog that was open gives way without an answer.
    pub fn show(&mut self, name: impl Into<String>, mut dialog: Dialog) {
        dialog.close();
        let name = name.into();
        self.answers.retain(|(of, _)| *of != name);
        self.dialog = Some((name, dialog));
        self.fresh = true;
        self.repaint = true;
    }
    /// Closes the current dialog after the application has accepted a form intent.
    pub fn close_dialog(&mut self) {
        if let Some((_, mut dialog)) = self.dialog.take() {
            dialog.close();
            self.repaint = true;
        }
        self.fresh = false;
    }
    /// Asks before abandoning edits in the current dialog.
    pub fn set_dialog_dirty(&mut self, dirty: bool) {
        if let Some((_, dialog)) = &mut self.dialog {
            dialog.set_dirty(dirty);
        }
    }
    /// Whether a dialog is open.
    pub fn is_dialog_open(&self) -> bool {
        self.dialog.is_some()
    }
    /// What the person answered in the dialog `name`, once.
    pub fn take_answer(&mut self, name: &str) -> Option<DialogResult> {
        let place = self.answers.iter().position(|(of, _)| of == name)?;
        self.answers.remove(place).map(|(_, answer)| answer)
    }
    /// Whether the content took the event that [`Self::on_event`] runs for, as a text field takes
    /// a Backspace. A shortcut of the application without Ctrl or Command, such as Delete for the
    /// chosen mail, asks this first.
    pub fn was_taken(&self) -> bool {
        self.taken
    }
    /// Paints the window anew. Only needed for what changes while the pointer moves or time goes
    /// by, everything else in [`Self::on_event`] is painted anyway.
    pub fn repaint(&mut self) {
        self.repaint = true;
    }
    /// Gives the keyboard to the control `id` and brings it into view, as to a name that is changed
    /// in place, or to the field that is wrong when a form cannot be saved. In an open dialog it is
    /// one of its fields.
    pub fn focus(&mut self, id: WidgetId) {
        self.focus = Some(id);
    }
    /// Has [`Self::on_event`] run again with an [`Event::Tick`] at the next picture, as for the
    /// progress of an upload. Ask again each time while there is something to do. An idle window
    /// takes no power.
    pub fn request_tick(&mut self) {
        self.tick = true;
    }

    fn themed<'a>(&self, theme: &'a Theme, c: &UiContext<'_>) -> UiContext<'a> {
        UiContext {
            theme,
            focused: None,
            scale_factor: c.scale_factor,
            compact: c.compact || self.window.width < PHONE,
            focus_visible: c.focus_visible,
        }
    }
    /// Tab came from nowhere, as in a window that just opened, or from the last control. It goes to
    /// the first one, or with Shift to the last one.
    fn enter(&mut self, tab: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let ctx = UiContext {
            focused: Some(self.child.id()),
            ..*ctx
        };
        let mut result = self.child.handle_event(tab, &ctx);
        // Content that is a single control does not take the key, and gets the keyboard.
        result.request_focus = true;
        result.release_focus = false;
        result.handled = true;
        result.needs_repaint = true;
        result
    }
    fn chosen<'a>(&'a self, c: &UiContext<'a>) -> std::borrow::Cow<'a, Theme> {
        effective(self.theme.as_ref().unwrap_or(c.theme), c)
    }
    /// Lets the application react to `event`, and opens the dialog it may have asked for.
    fn react(&mut self, event: &Event, theme: &Theme, c: &UiContext<'_>) -> EventResponse {
        if let Some((name, dialog)) = &mut self.dialog {
            if let Some(answer) = dialog.take_result() {
                self.answers.push_back((name.clone(), answer));
            }
            if !dialog.is_open() && !self.fresh {
                self.dialog = None;
            }
        }
        self.tick = false;
        if let Some(mut react) = self.react.take() {
            react(self, event);
            // It may have been replaced meanwhile.
            self.react.get_or_insert(react);
        }
        let mut result = EventResponse::IGNORED;
        let ctx = self.themed(theme, c);
        if let Some((_, dialog)) = self.dialog.as_mut().filter(|_| self.fresh) {
            self.fresh = false;
            result = dialog.open_animated(&ctx);
            result.request_focus = true;
            result.request_tick |= dialog.wants_tick();
            // Nothing under the dialog stays highlighted.
            let away = Event::PointerMove(Point::new(-1., -1.));
            self.child.handle_event(&away, &ctx);
        }
        if let Some(id) = self.focus.take() {
            let target: &mut dyn Widget = match &mut self.dialog {
                Some((_, dialog)) => dialog,
                None => &mut self.child,
            };
            let ctx = UiContext {
                focused: Some(target.id()),
                ..ctx
            };
            for action in [AccessAction::Focus, AccessAction::ScrollIntoView] {
                let done = target.handle_accessibility_action(id, &action, &ctx);
                result.request_tick |= done.request_tick;
            }
            result.request_focus = true;
            self.repaint = true;
        }
        result.request_tick |= self.tick;
        result.needs_repaint |= std::mem::take(&mut self.repaint)
            || !matches!(event, Event::PointerMove(_) | Event::Tick { .. });
        result
    }
}

/// Whether `event` belongs to what the person points at or types into.
fn is_input(event: &Event) -> bool {
    event.pointer_position().is_some()
        || matches!(
            event,
            Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput(_) | Event::Ime(_)
        )
}

impl<W: Widget> Widget for WindowRoot<W> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.tick
            || self.child.wants_tick()
            || self.dialog.as_ref().is_some_and(|(_, d)| d.wants_tick())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        match self.dialog {
            Some(_) => None,
            None if self.tick => None,
            None => self.child.tick_interval_ms(),
        }
    }
    fn measure(&self, l: Constraints, _: &UiContext<'_>) -> Size {
        Size::new(l.max_width, l.max_height)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.window = window_viewport().unwrap_or(r);
        let theme = self.chosen(c).into_owned();
        let mut ctx = self.themed(&theme, c);
        let margin = self.margin.unwrap_or_else(|| window_margin(&ctx));
        // What scrolls down to the edge makes room for the bar of a phone itself.
        let mut safe = safe_area();
        safe.bottom *= f32::from(margin > 0.);
        let room = self.window.inset(safe).inset(Insets::all(margin));
        let here = c.is_focused(self.id);
        ctx.focused = (here && self.dialog.is_none()).then(|| self.child.id());
        let mut nodes = vec![self.child.layout(room, &ctx)];
        if let Some((_, dialog)) = &mut self.dialog {
            ctx.focused = here.then(|| dialog.id());
            nodes.push(dialog.layout(self.window, &ctx));
        }
        LayoutNode::new(self.id, "Window", WidgetRole::Container, self.window).with_children(nodes)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let theme = self.chosen(c);
        let mut ctx = self.themed(&theme, c);
        // Also behind what a phone draws over the window.
        canvas.fill_rect(self.window.inflate(BEYOND), theme.palette.bg);
        let here = c.is_focused(self.id);
        ctx.focused = (here && self.dialog.is_none()).then(|| self.child.id());
        self.child.paint(canvas, &ctx);
        if let Some((_, dialog)) = &self.dialog {
            ctx.focused = here.then(|| dialog.id());
            dialog.paint(canvas, &ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let theme = self.chosen(c).into_owned();
        let mut ctx = self.themed(&theme, c);
        let here = c.is_focused(self.id);
        let mut result = EventResponse::IGNORED;
        let open = self.dialog.is_some();
        if let Some((_, dialog)) = &mut self.dialog {
            ctx.focused = here.then(|| dialog.id());
            result = dialog.handle_event(e, &ctx);
            // The keyboard goes back to the content, which remembers where it was.
            result.request_focus |= result.release_focus;
            result.release_focus = false;
            result.handled |= is_input(e);
            ctx.focused = None;
        } else if here {
            ctx.focused = Some(self.child.id());
        }
        if !open {
            result = self.child.handle_event(e, &ctx);
            if matches!(e, Event::KeyDown { key: Key::Tab, .. }) && !result.handled {
                result = self.enter(e, &ctx);
            }
        } else if !is_input(e) && !result.handled {
            result = result.merge(self.child.handle_event(e, &ctx));
        }
        self.taken = result.handled;
        result.merge(self.react(e, &theme, c))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let theme = self.chosen(c).into_owned();
        let mut ctx = self.themed(&theme, c);
        let result = match &mut self.dialog {
            Some((_, dialog)) => {
                ctx.focused = Some(dialog.id());
                let mut r = dialog.handle_accessibility_action(target, action, &ctx);
                r.request_focus |= std::mem::take(&mut r.release_focus);
                r
            }
            None => {
                ctx.focused = c.is_focused(self.id).then(|| self.child.id());
                self.child.handle_accessibility_action(target, action, &ctx)
            }
        };
        self.taken = result.handled;
        result.merge(self.react(&Event::Wake, &theme, c))
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        if !c.is_focused(self.id) {
            return None;
        }
        let theme = self.chosen(c);
        let mut ctx = self.themed(&theme, c);
        if let Some((_, dialog)) = &self.dialog {
            ctx.focused = Some(dialog.id());
            return dialog.ime_cursor_rect(&ctx);
        }
        ctx.focused = Some(self.child.id());
        self.child.ime_cursor_rect(&ctx)
    }
}
