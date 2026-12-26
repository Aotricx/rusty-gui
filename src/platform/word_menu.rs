//! The menu for a misspelled word. The window opens it over whatever it shows, for every text field
//! alike, so no screen has to pass a right click on. It finds the word in the tree of elements and
//! corrects it on the path that assistive technology types on, which undo takes back in one step.
use super::HostInput;
use crate::{
    AccessAction, AccessValue, Canvas, Constraints, Event, EventResponse, LayoutNode, MouseButton,
    Point, Rect, Size, Theme, UiContext, Widget, WidgetId, WidgetRole,
    accessibility::text_edit::{TextEdit, deliver},
    spelling::{self, Suggesting},
    widgets::{ContextMenu, MenuItem},
};
use std::{
    cell::{Cell, RefCell},
    ops::Range,
    rc::Rc,
};

/// The most suggestions, which the system sorts by how likely they are.
const SUGGESTIONS: usize = 5;
const LEARN: &str = "learn";
const IGNORE: &str = "ignore";

/// A misspelled word in the window.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Marked {
    field: WidgetId,
    /// Its bytes in the value of the field.
    range: Range<usize>,
    /// The paragraph it is in, and its bytes there.
    text: String,
    place: Range<usize>,
    /// Where it shows.
    parts: Vec<Rect>,
    /// Whether the caret is in it.
    current: bool,
}

/// The misspelled words that the tree of elements tells of.
pub(super) fn marked(layout: &LayoutNode, found: &mut Vec<Marked>) {
    let words = layout
        .semantics
        .as_ref()
        .filter(|s| !s.misspelled.is_empty());
    if let Some((semantics, value)) = words.and_then(|s| Some((s, text_of(s.value.as_ref())?))) {
        for word in &semantics.misspelled {
            let Some(before) = value.get(..word.range.start) else {
                continue;
            };
            let start = before.rfind('\n').map_or(0, |at| at + 1);
            let after = value.get(word.range.end..).unwrap_or_default();
            let end = word.range.end + after.find('\n').unwrap_or(after.len());
            let (x, y) = (layout.bounds.x, layout.bounds.y);
            let moved = |r: &Rect| Rect::new(r.x + x, r.y + y, r.width, r.height);
            let caret = semantics.text_selection.as_ref();
            found.push(Marked {
                field: layout.id,
                range: word.range.clone(),
                text: value[start..end].to_owned(),
                place: word.range.start - start..word.range.end - start,
                parts: word.parts.iter().map(moved).collect(),
                current: caret
                    .is_some_and(|c| c.start >= word.range.start && c.end <= word.range.end),
            });
        }
    }
    for child in &layout.children {
        marked(child, found);
    }
}

fn text_of(value: Option<&AccessValue>) -> Option<&str> {
    match value? {
        AccessValue::Text(text) => Some(text),
        AccessValue::Number { .. } => None,
    }
}

/// Takes no room, because the menu opens where the word is.
struct Nowhere(WidgetId);
impl Widget for Nowhere {
    fn id(&self) -> WidgetId {
        self.0
    }
    fn measure(&self, _: Constraints, _: &UiContext<'_>) -> Size {
        Size::ZERO
    }
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.0, "Spelling", WidgetRole::Container, bounds)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

enum Stage {
    /// The system looks for suggestions.
    Asking(Suggesting),
    Open(Box<ContextMenu<Nowhere>>, Vec<String>),
}

pub(super) struct WordMenu {
    word: Marked,
    /// The place of the pointer, or the word for who opened it with the keyboard.
    at: Rect,
    /// The look of the field, which an application may have chosen itself.
    theme: Theme,
    stage: Stage,
}

/// The menu while it is there. A frame paints it after the event that opened it.
pub(super) type Shared = Rc<RefCell<WordMenu>>;

impl WordMenu {
    fn items(suggestions: &[String]) -> Vec<MenuItem> {
        let mut items: Vec<_> = suggestions
            .iter()
            .enumerate()
            .map(|(i, word)| MenuItem::action(i.to_string(), word))
            .collect();
        if items.is_empty() {
            items.push(MenuItem::Action {
                id: "none".into(),
                label: "No suggestions".into(),
                shortcut_hint: None,
                danger: false,
                disabled: true,
            });
        }
        items.push(MenuItem::Separator);
        items.push(MenuItem::action(LEARN, "Learn word"));
        items.push(MenuItem::action(IGNORE, "Ignore"));
        items
    }

    fn within<'a>(theme: &'a Theme, ctx: &UiContext<'a>, id: WidgetId) -> UiContext<'a> {
        UiContext {
            theme,
            focused: Some(id),
            ..*ctx
        }
    }

    /// Whether the suggestions came, with which it opens.
    fn opened(&mut self, ctx: &UiContext<'_>) -> bool {
        let Stage::Asking(asked) = &self.stage else {
            return false;
        };
        let Some(mut found) = asked.take() else {
            return false;
        };
        found.truncate(SUGGESTIONS);
        let id = WidgetId::next();
        let mut menu = Box::new(ContextMenu::new(Nowhere(id), Self::items(&found)));
        let ctx = Self::within(&self.theme, ctx, id);
        menu.layout(self.at, &ctx);
        menu.open_beside(self.at, &ctx);
        self.stage = Stage::Open(menu, found);
        true
    }

    fn event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let Stage::Open(menu, _) = &mut self.stage else {
            return EventResponse::IGNORED;
        };
        let ctx = Self::within(&self.theme, ctx, menu.id());
        menu.handle_event(event, &ctx)
    }

    fn layout(&mut self, ctx: &UiContext<'_>) -> Option<LayoutNode> {
        let Stage::Open(menu, _) = &mut self.stage else {
            return None;
        };
        let ctx = Self::within(&self.theme, ctx, menu.id());
        menu.layout(self.at, &ctx).children.pop()
    }

    pub(super) fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if let Stage::Open(menu, _) = &self.stage {
            menu.paint(canvas, &Self::within(&self.theme, ctx, menu.id()));
        }
    }
}

type Answer = (EventResponse, Option<WidgetId>);

impl HostInput {
    /// Reads the misspelled words of the last layout and adds the open menu to it.
    pub(super) fn note_words(&mut self, layout: &mut LayoutNode, ctx: &UiContext<'_>) {
        self.marked.clear();
        if spelling::any_marked() {
            marked(layout, &mut self.marked);
        }
        let menu = self.word_menu.as_ref();
        let node = menu.and_then(|menu| menu.borrow_mut().layout(ctx));
        let row = menu.and_then(|menu| match &menu.borrow().stage {
            Stage::Open(open, _) => open.current_row(),
            Stage::Asking(_) => None,
        });
        ROW.set(row.or(node.as_ref().map(|n| n.id)));
        if let Some(node) = node {
            layout.children.push(node);
        }
    }

    fn word_at(&self, pos: Point) -> Option<Marked> {
        let on = |word: &&Marked| word.parts.iter().any(|r| r.contains_half_open(pos));
        self.marked.iter().rfind(on).cloned()
    }
    /// Whether a misspelled word is at `pos`.
    pub(super) fn is_misspelled_at(&self, pos: Point) -> bool {
        self.word_at(pos).is_some()
    }

    /// Does for the menu what `event` means to it. `None` leaves the event to the widgets.
    pub(super) fn for_word_menu(
        &mut self,
        widget: &mut dyn Widget,
        event: &Event,
        ctx: UiContext<'_>,
    ) -> Option<Answer> {
        if let Some(menu) = self.word_menu.clone() {
            return self.menu_event(&menu, widget, event, ctx);
        }
        let right = MouseButton::Right;
        match event {
            // The press before the menu belongs to it, or a screen opens its own menu.
            Event::PointerDown { pos, button, .. } | Event::MultiClick { pos, button, .. }
                if *button == right && self.is_misspelled_at(*pos) =>
            {
                Some((EventResponse::HANDLED_REPAINT, ctx.focused))
            }
            Event::ContextMenu { pos } => {
                let word = self.word_at(*pos)?;
                Some(self.open_word_menu(widget, word, Rect::new(pos.x, pos.y, 0., 0.), ctx))
            }
            Event::KeyDown { key, modifiers, .. } if key.opens_context_menu(*modifiers) => {
                let field = crate::input::focused_editor(|| {
                    widget.ime_cursor_rect(&ctx);
                });
                self.open_at_caret(widget, field?, ctx)
            }
            _ => None,
        }
    }

    /// Opens the menu for the word that the caret of `field` is in.
    pub(super) fn open_at_caret(
        &mut self,
        widget: &mut dyn Widget,
        field: WidgetId,
        ctx: UiContext<'_>,
    ) -> Option<Answer> {
        let here = |word: &&Marked| word.field == field && word.current;
        let word = self.marked.iter().find(here)?.clone();
        let at = *word.parts.first()?;
        Some(self.open_word_menu(widget, word, at, ctx))
    }

    /// Selects the word, as every system does, and asks for suggestions.
    fn open_word_menu(
        &mut self,
        widget: &mut dyn Widget,
        word: Marked,
        at: Rect,
        ctx: UiContext<'_>,
    ) -> Answer {
        let bounds = self.bounds.unwrap_or(Rect::ZERO);
        let range = word.range.clone();
        let action = AccessAction::SetTextSelection(range.clone());
        let select = TextEdit::Select(range);
        let (mut response, focused) =
            self.edit_text(widget, word.field, &action, select, bounds, ctx);
        let (_, theme) = spelling::with_theme(|| widget.layout(bounds, &ctx));
        let asked = spelling::suggest(&word.text, word.place.clone());
        let menu = Rc::new(RefCell::new(WordMenu {
            word,
            at,
            theme: theme.unwrap_or_else(|| ctx.theme.clone()),
            stage: Stage::Asking(asked),
        }));
        menu.borrow_mut().opened(&ctx);
        self.word_menu = Some(menu);
        response = response.merge(EventResponse::HANDLED_REPAINT);
        self.keep_asking(&mut response);
        (response, focused)
    }

    /// Whether the menu waits for suggestions, with which a tick opens it.
    pub(super) fn awaits_suggestions(&self) -> bool {
        let menu = self.word_menu.as_ref();
        menu.is_some_and(|m| matches!(m.borrow().stage, Stage::Asking(_)))
    }

    /// Asks for frames until the suggestions are there.
    fn keep_asking(&mut self, response: &mut EventResponse) {
        if self.awaits_suggestions() {
            response.request_tick = true;
            self.armed = true;
            self.still_ms = 0.;
        }
    }

    fn menu_event(
        &mut self,
        menu: &Shared,
        widget: &mut dyn Widget,
        event: &Event,
        ctx: UiContext<'_>,
    ) -> Option<Answer> {
        let asking = matches!(menu.borrow().stage, Stage::Asking(_));
        match event {
            Event::Tick { .. } => {
                let opened = menu.borrow_mut().opened(&ctx);
                let own = menu.borrow_mut().event(event, &ctx);
                self.word_menu = None;
                let (response, focused) = self.dispatch(widget, event, ctx);
                self.word_menu = Some(menu.clone());
                let mut response = response.merge(own);
                response.needs_repaint |= opened;
                self.armed |= own.request_tick;
                self.keep_asking(&mut response);
                Some((response, focused))
            }
            // Work from elsewhere goes on below it.
            Event::Wake | Event::User(_) | Event::FileDialog(_) | Event::MenuAction(_) => None,
            Event::PointerMove(_) | Event::PointerUp { .. } | Event::KeyUp { .. } if asking => None,
            Event::FocusLost | Event::FocusGained | Event::Resize(_) | Event::ScreensChanged => {
                self.word_menu = None;
                None
            }
            // Another right click asks for the word that is there.
            _ if asking
                || matches!(
                    event,
                    Event::PointerDown {
                        button: MouseButton::Right,
                        ..
                    }
                ) =>
            {
                self.word_menu = None;
                let (mut response, focused) = self.dispatch(widget, event, ctx);
                response.needs_repaint = true;
                Some((response, focused))
            }
            _ => {
                let mut response = menu.borrow_mut().event(event, &ctx);
                let chosen = match &mut menu.borrow_mut().stage {
                    Stage::Open(open, found) => {
                        let action = open.take_action();
                        let is_open = open.is_open();
                        action.map(|a| (a, found.clone())).ok_or(is_open)
                    }
                    Stage::Asking(_) => Err(true),
                };
                response = response.in_popup(event);
                self.cursor = response.cursor.unwrap_or_default();
                match chosen {
                    Err(true) => Some((response, ctx.focused)),
                    Err(false) => {
                        self.word_menu = None;
                        response.needs_repaint = true;
                        Some((response, ctx.focused))
                    }
                    Ok((action, found)) => {
                        self.word_menu = None;
                        let word = menu.borrow().word.clone();
                        let (done, focused) = self.carry_out(widget, &word, &action, &found, ctx);
                        Some((response.merge(done), focused))
                    }
                }
            }
        }
    }

    fn carry_out(
        &mut self,
        widget: &mut dyn Widget,
        word: &Marked,
        action: &str,
        found: &[String],
        ctx: UiContext<'_>,
    ) -> Answer {
        let wrong = &word.text[word.place.clone()];
        let done = EventResponse::HANDLED_REPAINT;
        match action {
            LEARN => spelling::learn(wrong),
            IGNORE => spelling::ignore(wrong),
            _ => {
                let index = action.parse::<usize>().ok();
                let Some(right) = index.and_then(|i| found.get(i)) else {
                    return (done, ctx.focused);
                };
                // The text may have changed below the menu, as from another computer.
                let layout = widget.layout(self.bounds.unwrap_or(Rect::ZERO), &ctx);
                let tree = crate::AccessibilityTree::from_layout(&layout, None);
                let value = tree
                    .find(word.field)
                    .and_then(|n| text_of(n.value.as_ref()));
                if value.and_then(|v| v.get(word.range.clone())) != Some(wrong) {
                    return (done, ctx.focused);
                }
                let steps = vec![
                    TextEdit::Select(word.range.clone()),
                    TextEdit::Insert(right.clone()),
                ];
                let ((typed, focused), _) =
                    deliver(word.field, steps, |event| self.dispatch(widget, event, ctx));
                return (typed.merge(done), focused);
            }
        }
        (done, ctx.focused)
    }

    /// Presses the row `target` of the open menu for assistive technology. Any other element closes
    /// the menu first.
    pub(super) fn act_on_menu(
        &mut self,
        widget: &mut dyn Widget,
        target: WidgetId,
        action: &AccessAction,
        ctx: UiContext<'_>,
    ) -> Option<Answer> {
        let menu = self.word_menu.clone()?;
        let node = menu.borrow_mut().layout(&ctx);
        let row = node.and_then(|n| n.children.into_iter().find(|row| row.id == target));
        let Some(row) = row else {
            self.word_menu = None;
            return None;
        };
        if !matches!(action, AccessAction::Press) {
            return Some((EventResponse::IGNORED, ctx.focused));
        }
        let (pos, button) = (row.bounds.center(), MouseButton::Left);
        let modifiers = crate::Modifiers::default();
        let down = Event::PointerDown {
            pos,
            button,
            modifiers,
        };
        let up = Event::PointerUp {
            pos,
            button,
            modifiers,
        };
        let (first, _) = self.dispatch(widget, &down, ctx);
        let (second, focused) = self.dispatch(widget, &up, ctx);
        Some((first.merge(second), focused))
    }

    /// `widget` with the open menu over it, for a frame.
    pub(super) fn with_menu<'a>(&self, widget: &'a dyn Widget) -> WithMenu<'a> {
        WithMenu {
            widget,
            menu: self.word_menu.clone(),
        }
    }
}

thread_local! {
    /// The row that the keyboard is on in the last layout, or else the menu itself.
    static ROW: Cell<Option<WidgetId>> = const { Cell::new(None) };
}

/// The row of the open menu that has the keyboard, where `layout` has the menu.
pub(super) fn current_row(layout: &LayoutNode) -> Option<WidgetId> {
    let row = ROW.get()?;
    let menu = layout.children.last()?;
    let shows = menu.id == row || menu.children.iter().any(|n| n.id == row);
    shows.then_some(row)
}

/// A widget with the menu over it, to paint.
pub(super) struct WithMenu<'a> {
    widget: &'a dyn Widget,
    menu: Option<Shared>,
}

impl Widget for WithMenu<'_> {
    fn id(&self) -> WidgetId {
        self.widget.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.widget.measure(c, ctx)
    }
    /// Only what is painted passes through here.
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.id(), "Window", WidgetRole::Container, bounds)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.widget.paint(canvas, ctx);
        if let Some(menu) = &self.menu {
            menu.borrow().paint(canvas, ctx);
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Modifiers, TextEditor, platform::headless::HeadlessHost, spelling::Checker};

    struct Two;
    impl Checker for Two {
        fn misspelled(&mut self, text: &str) -> Vec<Range<usize>> {
            text.find("twxo").map(|at| at..at + 4).into_iter().collect()
        }
        fn suggestions(&mut self, _: &str, _: Range<usize>) -> Vec<String> {
            vec!["two".into()]
        }
        fn learn(&mut self, _: &str) {}
        fn ignore(&mut self, _: &str) {}
    }

    /// Windows needs longer for suggestions than a person for a click. The menu never came then.
    #[test]
    fn the_menu_opens_when_the_button_is_let_go_before_the_suggestions_come() {
        spelling::use_checker(Two);
        let widget = TextEditor::new().with_value("one twxo");
        let id = widget.id();
        let mut host = HeadlessHost::new(widget, Theme::default_light(), 360, 240, 1., false);
        host.focused = Some(id);
        host.layout();
        let pos = host.input.marked[0].parts[0].center();
        let (button, modifiers) = (MouseButton::Right, Modifiers::default());
        host.dispatch(&Event::PointerDown {
            pos,
            button,
            modifiers,
        });
        host.dispatch(&Event::ContextMenu { pos });
        // The checker of a test answers at once, so ask it again.
        let menu = host.input.word_menu.clone().expect("a menu");
        menu.borrow_mut().stage = Stage::Asking(spelling::suggest("one twxo", 4..8));
        host.dispatch(&Event::PointerUp {
            pos,
            button,
            modifiers,
        });
        host.dispatch(&Event::PointerMove(Point::new(pos.x + 1., pos.y)));
        host.step_tick(16.);
        assert!(matches!(menu.borrow().stage, Stage::Open(..)));
    }
}
