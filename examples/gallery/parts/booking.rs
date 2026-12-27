//! A small app that books a house by the water: a map, a time to arrive, a basket, a card and a
//! ticket. All of it is made from the parts, and only the pictures and the words are its own.
use super::{STAYS, Stay, days, map_of_all, today};
use rusty_gui::{AccessAction, PageStack, layout_engine::Alignment, prelude::*};
use std::{cell::RefCell, rc::Rc};

/// A widget that lies on a page and that the app still talks to.
pub struct Held<W>(Rc<RefCell<W>>);
impl<W> Held<W> {
    fn new(w: W) -> Self {
        Self(Rc::new(RefCell::new(w)))
    }
    fn share(&self) -> Self {
        Self(self.0.clone())
    }
    fn with<T>(&self, f: impl FnOnce(&mut W) -> T) -> T {
        f(&mut self.0.borrow_mut())
    }
}
impl<W: Widget> Widget for Held<W> {
    fn id(&self) -> WidgetId {
        self.0.borrow().id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.borrow().measure(c, ctx)
    }
    fn fills_width(&self) -> bool {
        self.0.borrow().fills_width()
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.borrow_mut().layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.borrow().paint(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.0.borrow().wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.0.borrow().tick_interval_ms()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.0.borrow().ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.borrow_mut().handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let mut own = self.0.borrow_mut();
        own.handle_accessibility_action(id, action, ctx)
    }
}

fn wide() -> Sizing {
    Sizing::new(Length::Fill, Length::Shrink)
}
/// A page that scrolls, with its one button below it where a thumb reaches it.
fn page(content: Column, action: &Held<Button>) -> Column {
    let content = Container::new(content).with_padding(Insets::symmetric(16., 12.));
    let foot = Container::new(Column::new().push_sized(action.share(), wide()))
        .with_padding(Insets::symmetric(16., 12.));
    Column::new()
        .push_sized(
            Scrollable::new(content),
            Sizing::new(Length::Fill, Length::Fill),
        )
        .push_sized(foot, wide())
}
fn action(label: &str) -> Held<Button> {
    Held::new(Button::new(label).with_variant(ButtonVariant::Primary))
}

pub struct Booking {
    stack: PageStack,
    sheet: Held<PullUpSheet>,
    map: Held<MapView>,
    /// The house that was pressed on the map, above the list.
    near: Held<PictureCard>,
    cards: Vec<(usize, Held<PictureCard>)>,
    stay: usize,
    times: Held<SlotPicker>,
    basket: Held<Basket>,
    card: Held<PaymentField>,
    ticket: Held<TearTicket>,
    book: Held<Button>,
    pay: Held<Button>,
    done: Held<Button>,
}
fn near(stay: &Stay) -> PictureCard {
    stay.card().with_layout(PictureLayout::Row)
}
impl Booking {
    pub fn new() -> Self {
        let map = Held::new(map_of_all().with_locate(false).with_page_scrolling(true));
        map.with(|m| m.set_chosen(Some(STAYS[0].id)));
        let first = Held::new(near(&STAYS[0]));
        let mut cards = Vec::new();
        let mut shelf = Shelf::new("Close to the water").with_item_width(200.);
        for i in [4, 2, 5] {
            let card = Held::new(STAYS[i].card().with_swipes(false));
            shelf.add(card.share());
            cards.push((i, card));
        }
        let mut list = Column::new().with_gap(16.);
        for i in [1, 3] {
            let card = Held::new(near(&STAYS[i]));
            list = list.push_sized(card.share(), wide());
            cards.push((i, card));
        }
        let pane = Column::new()
            .with_gap(20.)
            .push_sized(first.share(), wide())
            .push_sized(shelf, wide())
            .push(SectionTitle::new("A little further out"))
            .push_sized(list, wide());
        let pane = Container::new(pane).with_padding(Insets::symmetric(16., 8.));
        let sheet = PullUpSheet::new(map.share(), Scrollable::new(pane))
            .with_stops([
                SheetStop::Height(140.),
                SheetStop::Part(0.6),
                SheetStop::Full,
            ])
            .with_stop(1);
        let sheet = Held::new(sheet);
        Self {
            stack: PageStack::new(sheet.share()),
            sheet,
            map,
            near: first,
            cards,
            stay: 0,
            times: Held::new(SlotPicker::new([])),
            basket: Held::new(Basket::new([])),
            card: Held::new(PaymentField::new()),
            ticket: Held::new(TearTicket::new("")),
            book: action("Choose a time"),
            pay: action("Pay"),
            done: action("Done"),
        }
    }
    /// Opens one of its pages without a press, for pictures.
    pub fn at_page(mut self, page: usize, ctx: &UiContext<'_>) -> Self {
        if page > 0 {
            self.open(0, ctx);
        }
        if page > 1 {
            self.times.with(|t| t.set_selected(Some((today(), 750))));
            self.pay_page(ctx);
        }
        if page > 2 {
            self.finish(ctx);
        }
        self
    }
    fn open(&mut self, stay: usize, ctx: &UiContext<'_>) -> EventResponse {
        self.stay = stay;
        let own = &STAYS[stay];
        self.times = Held::new(SlotPicker::new(days(today(), 14)));
        self.book = action("Choose a time");
        self.book.with(|b| b.set_disabled(true));
        let card = own.card().with_aspect(1.7);
        let content = Column::new()
            .with_gap(24.)
            .push_sized(card, wide())
            .push(SectionTitle::new("When do you arrive?"))
            .push_sized(self.times.share(), wide());
        let page = page(content, &self.book);
        self.stack.push(own.name, page, ctx)
    }
    fn when(&self) -> Option<String> {
        let formats = rusty_gui::locale::current();
        let (day, minute) = self.times.with(|t| t.selected())?;
        let day = formats.weekday_month_day(day);
        Some(format!("{day}, {}", formats.minutes(minute)))
    }
    fn pay_page(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        let Some(when) = self.when() else {
            return EventResponse::IGNORED;
        };
        let own = &STAYS[self.stay];
        let night = BasketItem::new("night", own.name, i64::from(own.price) * 100)
            .with_text(when)
            .with_picture(super::picture(own.pictures[0]))
            .with_count(1, 7);
        let breakfast = BasketItem::new("breakfast", "Breakfast", 950)
            .with_text("Bread, fruit and coffee")
            .with_picture(super::picture("mug"))
            .with_count(2, 8);
        let basket = Basket::new([night, breakfast]).with_extra("Cleaning", 1500);
        self.basket = Held::new(basket);
        self.card = Held::new(PaymentField::new().with_today(today()));
        self.pay = action("Pay");
        self.tell_price();
        let content = Column::new()
            .with_gap(28.)
            .push_sized(self.basket.share(), wide())
            .push_sized(self.card.share(), wide());
        let page = page(content, &self.pay);
        self.stack.push("Your booking", page, ctx)
    }
    fn tell_price(&self) {
        let total = self.basket.with(|b| b.total());
        let label = format!("Pay ${}.{:02}", total / 100, total % 100);
        self.pay.with(|b| b.set_label(&label));
    }
    fn finish(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        let own = &STAYS[self.stay];
        let nights = self
            .basket
            .with(|b| b.items().find(|i| i.id() == "night").map(BasketItem::count));
        let when = self.when().unwrap_or_default();
        let (day, time) = when.rsplit_once(", ").unwrap_or((&when, ""));
        let ticket = TearTicket::new(own.name)
            .with_text(own.text)
            .with_fact("Arrive", day)
            .with_fact("From", time)
            .with_fact("Nights", nights.unwrap_or(1).to_string())
            .with_fact("Door", "214 B")
            .with_stub("Tear at the door")
            .with_code("https://example.com/b/214B");
        self.ticket = Held::new(ticket);
        // The card is not needed any more, so nothing keeps it.
        self.card.with(PaymentField::clear);
        self.done = action("Done");
        let content = Column::new()
            .with_gap(20.)
            .with_align(Alignment::Center)
            .push(SectionTitle::new("See you by the water"))
            .push(self.ticket.share());
        let page = page(content, &self.done);
        self.stack.push("Your key", page, ctx)
    }
    fn play(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        let mut out = EventResponse::IGNORED;
        while let Some(event) = self.map.with(MapView::take_event) {
            if let MapEvent::Chosen(Some(id)) = event {
                if let Some(i) = STAYS.iter().position(|s| s.id == id) {
                    self.near.with(|n| *n = near(&STAYS[i]));
                    self.stay = i;
                    self.sheet.with(|s| s.set_stop(0));
                    out = EventResponse::HANDLED_REPAINT;
                }
            }
        }
        if self.near.with(PictureCard::was_opened) {
            return out.merge(self.open(self.stay, ctx));
        }
        let mut cards = self.cards.iter();
        if let Some((i, _)) = cards.find(|(_, c)| c.with(PictureCard::was_opened)) {
            return out.merge(self.open(*i, ctx));
        }
        if self.times.with(SlotPicker::take_change) {
            let label = self
                .when()
                .map_or("Choose a time".into(), |w| format!("Book {w}"));
            let free = self.times.with(|t| t.selected().is_some());
            self.book.with(|b| {
                b.set_label(&label);
                b.set_disabled(!free);
            });
            out = EventResponse::HANDLED_REPAINT;
        }
        if let Some(day) = self.times.with(SlotPicker::take_load) {
            let slots = [10, 12, 15].map(|hour| SlotTime::new(hour, 0));
            self.times.with(|t| t.set_slots(day, slots));
            out = EventResponse::HANDLED_REPAINT;
        }
        if self.book.with(Button::was_clicked) {
            out = out.merge(self.pay_page(ctx));
        }
        while self.basket.with(Basket::take_change).is_some() {
            self.tell_price();
            let empty = self.basket.with(|b| b.count() == 0);
            self.pay.with(|b| b.set_disabled(empty));
            out = out.merge(EventResponse::HANDLED_REPAINT);
        }
        if self.pay.with(Button::was_clicked) | self.card.with(PaymentField::take_submit) {
            let paid =
                self.basket.with(|b| b.count() > 0) && self.card.with(|c| c.check().is_some());
            out = out.merge(if paid {
                self.finish(ctx)
            } else {
                EventResponse::HANDLED_REPAINT
            });
        }
        if self.ticket.with(TearTicket::take_torn) {
            let state = TicketState::Used("Welcome. The door is open.".into());
            self.ticket.with(|t| t.set_state(state));
            out = out.merge(EventResponse::HANDLED_REPAINT);
        }
        if self.done.with(Button::was_clicked) {
            while self.stack.depth() > 1 {
                out = out.merge(self.stack.pop(ctx));
            }
        }
        out
    }
}
impl Widget for Booking {
    fn id(&self) -> WidgetId {
        self.stack.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.stack.measure(c, ctx)
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.stack.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.stack.paint(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.stack.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.stack.tick_interval_ms()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.stack.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.stack.handle_event(e, ctx);
        let mut response = response.merge(self.play(ctx));
        response.request_tick |= self.wants_tick();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let response = self.stack.handle_accessibility_action(id, action, ctx);
        let mut response = response.merge(self.play(ctx));
        response.request_tick |= self.wants_tick();
        response
    }
}
