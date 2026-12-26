//! The places of the app, and the pages that lie over them.
use super::{
    chats::{Chat, Talk, chats, rows},
    parts::{Ask, Place, Post, Shared},
    places, shell,
};
use rusty_gui::{AccessAction, prelude::*};

type List = Place<PullToRefresh<Scrollable<Column>>>;

/// The bar and what it shows. On a tablet the bar stands at the side, and a chat beside the list.
struct Home {
    id: WidgetId,
    bar: TabBar,
    chats: Shared<List>,
    others: [Box<dyn Widget>; 4],
    /// The chat beside the list.
    beside: Option<(usize, Place<Shared<Talk>>)>,
    nothing: EmptyState,
    /// What has the keyboard: the bar, the place or the chat beside it.
    on: usize,
    parts: [Rect; 3],
}
const PLACES: [&str; 5] = ["chats", "terminal", "watch", "pictures", "settings"];
/// Whether a chat stands beside the list. A phone on its side is wide too, but too low for a bar at
/// the side of two columns. The keyboard does not count: a tablet stays one while a person types.
fn wide(size: Size) -> bool {
    let height = size.height + rusty_gui::overlay::keyboard_height();
    size.width >= 700. && height >= 500.
}

impl Home {
    fn part(&mut self, i: usize) -> Option<&mut dyn Widget> {
        match (i, self.bar.selected()) {
            (0, _) => Some(&mut self.bar),
            (1, 0) => Some(&mut self.chats),
            (1, n) => self.others.get_mut(n - 1).map(|w| w.as_mut() as _),
            (_, 0) => Some(match &mut self.beside {
                Some(b) => &mut b.1,
                None => &mut self.nothing,
            }),
            _ => None,
        }
    }
    fn peek(&self, i: usize) -> Option<&dyn Widget> {
        match (i, self.bar.selected()) {
            (0, _) => Some(&self.bar),
            (1, 0) => Some(&self.chats),
            (1, n) => self.others.get(n - 1).map(|w| w.as_ref()),
            (_, 0) => Some(match &self.beside {
                Some(b) => &b.1,
                None => &self.nothing,
            }),
            _ => None,
        }
    }
    fn context<'a>(&self, i: usize, ctx: &UiContext<'a>) -> UiContext<'a> {
        let id = self.peek(i).map(Widget::id);
        UiContext {
            focused: id.filter(|_| ctx.is_focused(self.id) && self.on == i),
            ..*ctx
        }
    }
    fn tell(&mut self, i: usize, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let sub = self.context(i, ctx);
        self.part(i)
            .map_or(EventResponse::IGNORED, |w| w.handle_event(e, &sub))
    }
}
impl Widget for Home {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        (0..3).any(|i| self.peek(i).is_some_and(Widget::wants_tick))
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let wide = wide(r.size());
        self.bar.set_upright(wide);
        let bar = self.bar.measure(Constraints::loose(r.size()), ctx);
        self.parts = if wide {
            let w = bar.width;
            let rest = Rect::new(r.x + w, r.y, r.width - w, r.height);
            let list = if self.bar.selected() == 0 {
                (rest.width * 0.4).clamp(280., 380.)
            } else {
                rest.width
            };
            [
                Rect::new(r.x, r.y, w, r.height),
                Rect::new(rest.x, r.y, list, r.height),
                Rect::new(rest.x + list, r.y, rest.width - list, r.height),
            ]
        } else {
            let h = bar.height.min(r.height);
            [
                Rect::new(r.x, r.bottom() - h, r.width, h),
                Rect::new(r.x, r.y, r.width, r.height - h),
                Rect::ZERO,
            ]
        };
        let mut nodes = vec![];
        for (i, place) in self.parts.into_iter().enumerate() {
            let sub = self.context(i, ctx);
            if let Some(w) = self.part(i).filter(|_| !place.is_empty()) {
                nodes.push(w.layout(place, &sub));
            }
        }
        LayoutNode::new(self.id, "Home", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        for i in [1, 2, 0] {
            let place = self.parts[i];
            if let Some(w) = self.peek(i).filter(|_| !place.is_empty()) {
                w.paint(c, &self.context(i, ctx));
            }
        }
        let side = self.parts[2];
        if !side.is_empty() {
            let line = Rect::new(side.x, side.y, ctx.theme.border_width(), side.height);
            c.fill_rect(line, ctx.theme.palette.border);
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.peek(self.on)?
            .ime_cursor_rect(&self.context(self.on, ctx))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let all = matches!(
            e,
            Event::Tick { .. }
                | Event::FocusLost
                | Event::PointerMove(_)
                | Event::PointerUp { .. }
                | Event::Wake
        );
        let at = e.pointer_position();
        let mut response = EventResponse::IGNORED;
        // A menu that is open may lie over another part.
        for i in [1, 2, 0] {
            let here = at.map_or(self.on == i, |p| self.parts[i].contains_half_open(p));
            if all || here || (i == 1 && at.is_some()) {
                let own = self.tell(i, e, ctx);
                if own.request_focus && self.on != i {
                    let before = self.on;
                    let lost = self.tell(before, &Event::FocusLost, ctx);
                    self.on = i;
                    response = response.merge(lost);
                }
                response = response.merge(own);
                if own.handled && !all {
                    break;
                }
            }
        }
        if let Some(place) = self.bar.take_choice() {
            self.on = 0;
            if place == 0 {
                // Pressed again, it goes back to the top of the list.
                let top = Point::ZERO;
                let go = |list: &mut List| list.child.child.scroll_to_smooth(top, ctx);
                response = response.merge(self.chats.with(go));
            }
            response = response.merge(EventResponse::HANDLED_REPAINT);
        }
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        for i in 0..3 {
            let sub = self.context(i, ctx);
            let Some(w) = self.part(i) else { continue };
            let response = w.handle_accessibility_action(target, action, &sub);
            if response.request_focus {
                self.on = i;
            }
            if response.handled || response.needs_repaint || response.request_focus {
                return response;
            }
        }
        EventResponse::IGNORED
    }
}

pub struct PhoneApp {
    film: Shared<MediaPlayer>,
    /// The film has the whole screen.
    whole: bool,
    stack: PageStack,
    home: Shared<Home>,
    list: Shared<List>,
    chats: Vec<(usize, Chat)>,
    post: Post,
    ask: Sheet,
    /// The chat over the places, on a phone.
    talk: Option<(usize, Shared<Talk>)>,
    /// How long the list has been loading.
    loading: Option<f32>,
    start: String,
    /// What was typed in the chat that opens.
    draft: String,
    /// It was open before, so it does not come in again.
    back_here: bool,
    size: Size,
    /// The same for every layout, as a screen reader takes another one for another screen.
    root: WidgetId,
}

impl PhoneApp {
    pub fn new(plays: bool) -> Self {
        let post = Post::default();
        let (film, watching) = places::watching(plays);
        let chats: Vec<_> = chats().into_iter().enumerate().collect();
        let all = Scrollable::new(rows(&chats, None, &post));
        let list = Shared::new(Place::new("Chats", PullToRefresh::new(all)));
        let mut bar = TabBar::new([
            TabBarItem::new("Chats", IconName::Chat),
            TabBarItem::new("Terminal", IconName::Laptop),
            TabBarItem::new("Watch", IconName::Play),
            TabBarItem::new("Pictures", IconName::Picture),
            TabBarItem::new("Settings", IconName::Settings),
        ]);
        bar.set_badge(0, 2);
        let home = Shared::new(Home {
            id: WidgetId::next(),
            bar,
            chats: list.clone(),
            others: [
                Box::new(shell::computer()),
                Box::new(watching),
                Box::new(places::pictures(&post)),
                Box::new(places::settings(&post, plays)),
            ],
            beside: None,
            nothing: EmptyState::new("No chat open", "Choose one from the list."),
            on: 0,
            parts: [Rect::ZERO; 3],
        });
        Self {
            film,
            whole: false,
            stack: PageStack::new(home.clone()),
            home,
            list,
            chats,
            post,
            ask: Sheet::new("Sign out?", SheetSide::Bottom)
                .with_body("Your chats stay on this phone until you sign in again.")
                .with_actions("Stay", "Sign out")
                .with_danger(),
            talk: None,
            loading: None,
            start: String::new(),
            draft: String::new(),
            back_here: false,
            size: Size::ZERO,
            root: WidgetId::next(),
        }
    }
    /// Begins at `route`: `terminal`, `watch`, `pictures`, `settings`, `chat`, `album` or `ask`.
    pub fn visit(&mut self, route: &str) {
        self.start = route.to_owned();
    }
    /// The page that is open and what is typed on it, for the next start.
    #[allow(dead_code)]
    pub fn save(&mut self) -> String {
        let beside = self
            .home
            .with(|h| h.beside.as_ref().map(|b| (b.0, b.1.child.clone())));
        if let Some((key, talk)) = self.talk.clone().or(beside) {
            return format!("chat {key}\n{}", talk.with(|t| t.draft().to_owned()));
        }
        let place = self.home.with(|h| h.bar.selected());
        PLACES[place].to_owned()
    }
    #[allow(dead_code)]
    pub fn restore(&mut self, saved: &str) {
        self.start = saved.to_owned();
    }
    fn begin(&mut self, ctx: &UiContext<'_>) {
        let start = std::mem::take(&mut self.start);
        let place = PLACES.iter().position(|name| *name == start);
        if let Some(place) = place {
            self.home.with(|h| h.bar.select(place, ctx));
            self.stack.pop(ctx);
            self.talk = None;
        }
        // A chat that was open before the system ended the app.
        if let Some((key, draft)) = start.strip_prefix("chat ").and_then(|s| s.split_once('\n')) {
            self.post.put(Ask::Open(key.parse().unwrap_or(0)));
            self.draft = draft.to_owned();
            self.back_here = true;
        }
        match start.as_str() {
            "chat" => self.post.put(Ask::Open(0)),
            "album" => self.post.put(Ask::Picture(2)),
            "ask" => self.post.put(Ask::SignOut),
            _ => {}
        }
    }
    fn film_context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: ctx.focused.map(|_| self.film.id()),
            ..*ctx
        }
    }
    fn relist(&mut self) {
        let news = self.chats.iter().filter(|c| c.1.unread).count();
        let open = self.home.with(|h| h.beside.as_ref().map(|b| b.0));
        let all = rows(&self.chats, open, &self.post);
        self.list.with(|l| l.child.child.child = all);
        self.home.with(|h| h.bar.set_badge(0, news as u32));
    }
    fn chat(&mut self, key: usize) -> Option<&mut Chat> {
        let found = self.chats.iter_mut().find(|c| c.0 == key);
        found.map(|c| &mut c.1)
    }
    fn settle(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = EventResponse::IGNORED;
        if !self.start.is_empty() && self.size.width > 0. {
            self.begin(ctx);
        }
        while let Some(ask) = self.post.take() {
            response = response.merge(EventResponse::HANDLED_REPAINT);
            match ask {
                Ask::Open(key) => {
                    let Some(chat) = self.chat(key) else { continue };
                    chat.unread = false;
                    let (name, talk) = (chat.name, Shared::new(Talk::new(chat)));
                    talk.with(|t| t.set_draft(&std::mem::take(&mut self.draft)));
                    if wide(self.size) {
                        self.home
                            .with(|h| h.beside = Some((key, Place::new(name, talk))));
                    } else {
                        self.talk = Some((key, talk.clone()));
                        response = response.merge(self.stack.push(name, talk, ctx));
                        if std::mem::take(&mut self.back_here) {
                            self.stack.handle_event(&Event::Tick { dt_ms: 1000. }, ctx);
                        }
                    }
                    self.relist();
                }
                Ask::Mark(key) => {
                    if let Some(chat) = self.chat(key) {
                        chat.unread = !chat.unread;
                    }
                    self.relist();
                }
                Ask::Archive(key) | Ask::Delete(key) => {
                    self.chats.retain(|c| c.0 != key);
                    self.home.with(|h| h.beside.take_if(|b| b.0 == key));
                    self.relist();
                    rusty_gui::platform::haptic(rusty_gui::platform::Haptic::Success);
                }
                Ask::Picture(n) => {
                    let album = places::album(n, ctx);
                    response = response.merge(self.stack.push("Pictures", album, ctx));
                }
                Ask::SignOut => response = response.merge(self.ask.open_animated(ctx)),
            }
        }
        // Turned upright, the chat beside the list becomes a page of its own, and back.
        if wide(self.size) {
            if let Some((key, talk)) = self.talk.take() {
                let name = self.chat(key).map_or("", |c| c.name);
                self.home
                    .with(|h| h.beside = Some((key, Place::new(name, talk))));
                response = response.merge(self.stack.pop(ctx));
                self.stack.handle_event(&Event::Tick { dt_ms: 1000. }, ctx);
                self.stack.take_change();
                self.relist();
            }
        } else if self.size.width > 0. {
            if let Some((key, Place { child: talk, .. })) = self.home.with(|h| h.beside.take()) {
                let name = self.chat(key).map_or("", |c| c.name);
                self.talk = Some((key, talk.clone()));
                response = response.merge(self.stack.push(name, talk, ctx));
                self.relist();
            }
        }
        if self.stack.take_change() == Some(1) {
            self.talk = None;
        }
        self.ask.take_result();
        while let Some(event) = self.film.with(MediaPlayer::take_event) {
            if let MediaPlayerEvent::FullScreen(on) = event {
                self.whole = on;
                response = response.merge(EventResponse::HANDLED_REPAINT);
            }
        }
        if self.list.with(|l| l.child.take_request()) {
            self.loading = Some(0.);
        }
        if let (Some(since), Event::Tick { dt_ms }) = (&mut self.loading, e) {
            *since += dt_ms;
            if *since > 1200. {
                self.loading = None;
                if let Some((_, chat)) = self.chats.iter_mut().find(|c| !c.1.unread) {
                    chat.unread = true;
                    chat.time = "Now";
                    chat.last = "Are you on the train already?".into();
                    chat.said.push((false, chat.last.clone()));
                }
                self.relist();
                let done = self.list.with(|l| l.child.set_refreshing(false, ctx));
                response = response.merge(done);
            }
        }
        response.request_tick |= self.loading.is_some();
        response
    }
}
impl Widget for PhoneApp {
    fn id(&self) -> WidgetId {
        self.stack.id()
    }
    fn wants_tick(&self) -> bool {
        // The window was turned, and the open chat belongs elsewhere now.
        let elsewhere = if wide(self.size) {
            self.talk.is_some()
        } else {
            self.home.with(|h| h.beside.is_some())
        };
        elsewhere
            || !self.start.is_empty()
            || self.loading.is_some()
            || self.film.wants_tick()
            || self.stack.wants_tick()
            || self.ask.wants_tick()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if self.whole {
            return self.film.layout(r, ctx);
        }
        self.size = r.size();
        let mut root = LayoutNode::new(self.root, "Pocket", WidgetRole::Container, r)
            .with_children(vec![self.stack.layout(r, ctx)]);
        if self.ask.is_open() {
            root.children.push(self.ask.layout(r, ctx));
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.whole {
            return self.film.paint(c, &self.film_context(ctx));
        }
        self.stack.paint(c, ctx);
        self.ask.paint(c, ctx);
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if self.ask.is_open() {
            return None;
        }
        self.stack.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.whole {
            let response = self.film.handle_event(e, &self.film_context(ctx));
            return response.merge(self.settle(e, ctx));
        }
        let sheet = UiContext {
            focused: ctx.focused.map(|_| self.ask.id()),
            ..*ctx
        };
        let mut response = self.ask.handle_event(e, &sheet);
        if !self.ask.is_open() && !response.handled || matches!(e, Event::Tick { .. }) {
            response = response.merge(self.stack.handle_event(e, ctx));
        }
        response.merge(self.settle(e, ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.whole {
            let sub = self.film_context(ctx);
            let response = self.film.handle_accessibility_action(target, action, &sub);
            return response.merge(self.settle(&Event::Wake, ctx));
        }
        let mut response = self.ask.handle_accessibility_action(target, action, ctx);
        if !response.handled && !self.ask.is_open() {
            response = self.stack.handle_accessibility_action(target, action, ctx);
        }
        response.merge(self.settle(&Event::Wake, ctx))
    }
}
