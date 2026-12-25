//! The list of chats, and one of them.
use super::parts::{Ask, Post, watch};
use rusty_gui::{AccessAction, AccessRole, Semantics, font, prelude::*};

pub struct Chat {
    pub name: &'static str,
    pub last: String,
    pub time: &'static str,
    pub unread: bool,
    pub said: Vec<(bool, String)>,
}
impl Chat {
    fn new(name: &'static str, time: &'static str, unread: bool, said: &[(bool, &str)]) -> Self {
        let said: Vec<_> = said.iter().map(|&(me, s)| (me, s.to_owned())).collect();
        Self {
            name,
            last: said.last().map_or(String::new(), |s| s.1.clone()),
            time,
            unread,
            said,
        }
    }
}

pub fn chats() -> Vec<Chat> {
    let quiet = |name, time, last| Chat::new(name, time, false, &[(false, last)]);
    vec![
        Chat::new(
            "Ada Lovelace",
            "9:41",
            true,
            &[
                (false, "Did the tests on the build machine finish?"),
                (true, "They did, all green. The release notes are left."),
                (
                    false,
                    "Good. Can you write them from the train? Three things changed:\n\n\
                     - **Messages** arrive while the app is closed\n\
                     - A film keeps playing with the screen off\n\
                     - `Export` takes half the time\n\nThe draft is at https://example.com/notes.",
                ),
            ],
        ),
        Chat::new(
            "Grace Hopper",
            "8:15",
            true,
            &[(false, "I found the bug. It was a moth.")],
        ),
        quiet("Alan Turing", "Yesterday", "Same time next week?"),
        quiet("Katherine Johnson", "Yesterday", "The numbers are right."),
        quiet("Edsger Dijkstra", "Tuesday", "There is a shorter way."),
        quiet("Barbara Liskov", "Tuesday", "That can stand in for it."),
        quiet("Donald Knuth", "Monday", "Beware of bugs in the above."),
        quiet("Margaret Hamilton", "Monday", "Ready for the landing."),
        quiet("Dennis Ritchie", "12 May", "Hello, world"),
        quiet("Radia Perlman", "11 May", "It found another path."),
        quiet("Ken Thompson", "9 May", "Fits on one page."),
        quiet("Frances Allen", "7 May", "Now it runs side by side."),
    ]
}

/// A chat in the list.
struct Row {
    id: WidgetId,
    avatar: Avatar,
    name: &'static str,
    last: String,
    time: &'static str,
    unread: bool,
    open: bool,
    bounds: Rect,
    pressed: bool,
    clicked: bool,
}
impl Row {
    fn lines(ctx: &UiContext<'_>) -> (f32, f32) {
        let scale = ctx.theme.type_scale;
        (
            font::line_height(scale.copy_lg),
            font::line_height(scale.copy),
        )
    }
}
impl Widget for Row {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (a, b) = Self::lines(ctx);
        let s = ctx.theme.spacing;
        c.constrain(Size::new(
            c.max_width,
            (a + b + s.s0_5).max(s.s8 * 1.5) + s.s6,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let s = ctx.theme.spacing;
        let side = s.s8 * 1.5;
        let face = Rect::new(r.x + s.s4, r.center().y - side * 0.5, side, side);
        self.avatar.layout(face, ctx);
        let news = if self.unread { "Unread. " } else { "" };
        let mut said = Semantics::new(AccessRole::Button)
            .named(self.name)
            .described(format!("{news}{}, {}", self.last, self.time));
        said.states.selected = self.open.then_some(true);
        LayoutNode::new(self.id, self.name, WidgetRole::Control, r).with_semantics(said)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, s, p) = (ctx.theme, ctx.theme.spacing, &ctx.theme.palette);
        let r = self.bounds;
        if self.pressed {
            c.fill_rect(r, p.press);
        } else if self.open {
            c.fill_rect(r, p.selected);
        }
        if ctx.is_focus_visible(self.id) {
            let radii = CornerRadii::all(t.radii.sm);
            c.stroke_rounded_rect(r.inflate(-t.focus_width), radii, t.focus_width, p.focus);
        }
        self.avatar.paint(c, ctx);
        let x = r.x + s.s4 + s.s8 * 1.5 + s.s3;
        let line = Rect::new(
            x,
            r.bottom() - t.border_width(),
            r.right() - x,
            t.border_width(),
        );
        c.fill_rect(line, p.border_subtle);
        let right = r.right() - s.s4;
        let (first, second) = Self::lines(ctx);
        let y = r.center().y - (first + second + s.s0_5) * 0.5;
        let (small, medium) = (t.type_scale.label, FontWeight::Medium);
        let when = font::measure_text(self.time, small, medium).width;
        let ink = if self.unread { p.accent_ink } else { p.muted };
        c.draw_text(self.time, Point::new(right - when, y), small, medium, ink);
        let weight = if self.unread {
            FontWeight::SemiBold
        } else {
            FontWeight::Medium
        };
        let fit = |text: &str, size: f32, weight, room: f32| {
            let text = text.lines().next().unwrap_or_default();
            let whole = font::measure_text(text, size, weight).width <= room;
            let mut short = text.to_owned();
            while !whole && !short.is_empty() {
                short.pop();
                if font::measure_text(&format!("{short}…"), size, weight).width <= room {
                    short.push('…');
                    break;
                }
            }
            short
        };
        let size = t.type_scale.copy_lg;
        let name = fit(self.name, size, weight, right - when - s.s2 - x);
        c.draw_text(&name, Point::new(x, y), size, weight, p.text);
        let dot = if self.unread { s.s5 } else { 0. };
        let size = t.type_scale.copy;
        let last = fit(&self.last, size, FontWeight::Regular, right - dot - x);
        let y = y + first + s.s0_5;
        c.draw_text(&last, Point::new(x, y), size, FontWeight::Regular, p.muted);
        if self.unread {
            let at = Point::new(right - s.s1_5, y + second * 0.5);
            c.fill_circle(at, s.s1_5 * 0.75, p.accent);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.bounds.contains_half_open(pos) => {
                self.pressed = true;
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp { pos, .. } if std::mem::take(&mut self.pressed) => {
                self.clicked = self.bounds.contains_half_open(pos);
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown {
                key: Key::Enter, ..
            } if ctx.is_focused(self.id) => {
                self.clicked = true;
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}

/// The rows that are left, with what a swipe and a held finger do to them.
///
/// `open` is the one that stands beside the list.
pub fn rows(chats: &[(usize, Chat)], open: Option<usize>, post: &Post) -> Column {
    let mut all = Column::new().with_gap(0.);
    if chats.is_empty() {
        return all.push(EmptyState::new(
            "No chats",
            "Archived chats come back with the next message.",
        ));
    }
    for (key, chat) in chats {
        let (key, post) = (*key, post.clone());
        let mark = if chat.unread { "Read" } else { "Unread" };
        let row = Row {
            id: WidgetId::next(),
            avatar: Avatar::new(chat.name).with_size(AvatarSize::Lg),
            name: chat.name,
            last: chat.last.clone(),
            time: chat.time,
            unread: chat.unread,
            open: open == Some(key),
            bounds: Rect::ZERO,
            pressed: false,
            clicked: false,
        };
        let menu = ContextMenu::new(
            row,
            [
                MenuItem::action("mark", format!("Mark as {}", mark.to_lowercase())),
                MenuItem::action("archive", "Archive"),
                MenuItem::action("delete", "Delete"),
            ],
        )
        .with_icon("mark", IconName::Circle)
        .with_icon("archive", IconName::Archive)
        .with_icon("delete", IconName::Trash);
        let row = SwipeActions::new(menu)
            .with_actions(
                SwipeSide::Trailing,
                [
                    SwipeAction::new("Archive").with_icon(IconName::Archive),
                    SwipeAction::new("Delete")
                        .with_icon(IconName::Trash)
                        .with_tone(SwipeTone::Danger),
                ],
            )
            .with_actions(
                SwipeSide::Leading,
                [SwipeAction::new(mark).with_icon(IconName::Circle)],
            );
        all = all.push(watch(row, move |row, _, _| {
            let ask = match row.take_action() {
                Some((SwipeSide::Leading, _)) => Some(Ask::Mark(key)),
                Some((_, 0)) => Some(Ask::Archive(key)),
                Some(_) => Some(Ask::Delete(key)),
                None => match row.child.take_action().as_deref() {
                    Some("mark") => Some(Ask::Mark(key)),
                    Some("archive") => Some(Ask::Archive(key)),
                    Some("delete") => Some(Ask::Delete(key)),
                    _ => std::mem::take(&mut row.child.child.clicked).then_some(Ask::Open(key)),
                },
            };
            if let Some(ask) = ask {
                post.put(ask);
            }
            EventResponse::IGNORED
        }));
    }
    if chats.is_empty() {
        all = all.push(
            Container::new(Text::new("Every chat is answered.").wrap(WrapMode::Word))
                .with_padding(Insets::all(24.)),
        );
    }
    all
}

/// One chat: what was said, and the field to answer.
pub struct Talk {
    id: WidgetId,
    name: &'static str,
    said: Conversation,
    draft: PromptInput,
    /// The answer that is being written, word by word.
    answer: Option<(usize, usize, f32)>,
    typing: bool,
    bounds: Rect,
}
const ANSWERS: [&str; 3] = [
    "Read it on the way. The second paragraph can go, the rest is **ready to send**.",
    "Then let us do that. I will tell the others, and you enjoy the window seat.",
    "Sounds right. One more thing: the picture on top is from last year.",
];
impl Talk {
    pub fn new(chat: &Chat) -> Self {
        let mut said = Conversation::new();
        for (me, text) in &chat.said {
            said.push(message(*me, text, chat.name));
        }
        Self {
            id: WidgetId::next(),
            name: chat.name,
            said,
            draft: PromptInput::new()
                .with_placeholder("Message")
                .with_label("Your message"),
            answer: None,
            typing: false,
            bounds: Rect::ZERO,
        }
    }
    pub fn draft(&self) -> &str {
        self.draft.value()
    }
    pub fn set_draft(&mut self, text: &str) {
        self.draft.set_value(text);
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let on = if self.typing {
            self.draft.id()
        } else {
            self.said.id()
        };
        UiContext {
            focused: ctx.is_focused(self.id).then_some(on),
            ..*ctx
        }
    }
    fn after(&mut self, e: &Event) -> EventResponse {
        let mut more = EventResponse::IGNORED;
        if let Some(sent) = self.draft.take_submitted() {
            self.said.push(Message::user(sent.text));
            let n = self.said.len() / 2 % ANSWERS.len();
            let begun = Message::assistant_streaming()
                .with_author(self.name)
                .with_avatar(Avatar::new(self.name));
            let at = self.said.push(begun);
            self.said.scroll_to_bottom();
            self.answer = Some((at, n, -600.));
            more = EventResponse::HANDLED_REPAINT;
        }
        if let (Some((at, n, since)), Event::Tick { dt_ms }) = (&mut self.answer, e) {
            let words = |ms: f32| (ms.max(0.) / 70.) as usize;
            let before = words(*since);
            *since += dt_ms;
            let now = words(*since);
            if now > before {
                let whole: Vec<_> = ANSWERS[*n].split_inclusive(' ').collect();
                let done = now >= whole.len();
                if let Some(m) = self.said.message_mut(*at) {
                    for word in whole.iter().take(now).skip(before) {
                        m.push_token(word);
                    }
                    if done {
                        m.finish_stream();
                    }
                }
                more = EventResponse::HANDLED_REPAINT;
                if done {
                    rusty_gui::platform::haptic(rusty_gui::platform::Haptic::Selection);
                    self.answer = None;
                }
            }
        }
        if let Some(link) = self.said.take_activated_link() {
            // Only web, mail and phone addresses open.
            let _ = rusty_gui::platform::open_address(&link);
        }
        more.request_tick = self.answer.is_some();
        more
    }
}
fn message(me: bool, text: &str, name: &str) -> Message {
    if me {
        Message::user(text)
    } else {
        Message::assistant(text)
            .with_author(name)
            .with_avatar(Avatar::new(name))
    }
}
impl Widget for Talk {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.answer.is_some() || self.said.wants_tick() || self.draft.wants_tick()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let sub = self.context(ctx);
        let (s, safe) = (ctx.theme.spacing, rusty_gui::overlay::safe_area());
        let width = (r.width - s.s6).min(s.s8 * 24.);
        let x = r.x + (r.width - width) * 0.5;
        let h = self.draft.fit(width, &sub).min(r.height * 0.6);
        let y = r.bottom() - safe.bottom.max(s.s2) - h;
        let field = Rect::new(x, y, width, h);
        let above = Rect::new(x, r.y, width, (y - s.s2 - r.y).max(0.));
        LayoutNode::new(self.id, "Chat", WidgetRole::Container, r).with_children(vec![
            self.said.layout(above, &sub),
            self.draft.layout(field, &sub),
        ])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let sub = self.context(ctx);
        self.said.paint(c, &sub);
        self.draft.paint(c, &sub);
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.typing
            .then(|| self.draft.ime_cursor_rect(&self.context(ctx)))?
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let sub = self.context(ctx);
        let keys = matches!(
            e,
            Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput(_) | Event::Ime(_)
        );
        let mut response = EventResponse::IGNORED;
        if !keys || self.typing {
            response = self.draft.handle_event(e, &sub);
            self.typing |= response.request_focus;
        }
        if !response.handled && (!keys || !self.typing) {
            let own = self.said.handle_event(e, &sub);
            if own.request_focus && !response.request_focus {
                self.typing = false;
            }
            response = response.merge(own);
        }
        response.merge(self.after(e))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let sub = self.context(ctx);
        let mut response = self.draft.handle_accessibility_action(target, action, &sub);
        self.typing |= response.request_focus;
        if !response.handled && !response.request_focus {
            response = self.said.handle_accessibility_action(target, action, &sub);
            if response.request_focus {
                self.typing = false;
            }
        }
        response.merge(self.after(&Event::Wake))
    }
}
