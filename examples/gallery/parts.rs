//! The parts whole apps are made of, each with something to do.
#[path = "parts/booking.rs"]
pub mod booking;
#[path = "parts/pictures.rs"]
pub mod pictures;
#[path = "parts/town.rs"]
pub mod town;

use super::stage::{Parts, Stage};
use pictures::picture;
use rusty_gui::{prelude::*, scene::ImageData};
use std::sync::Arc;
use town::{ORIGIN, spot, town};

/// A house to stay in.
pub struct Stay {
    pub id: &'static str,
    pub name: &'static str,
    pub text: &'static str,
    pub price: u32,
    pub old: u32,
    pub stars: f32,
    pub people: u32,
    pub at: (f64, f64),
    pub pictures: [&'static str; 3],
    pub badge: &'static str,
}
#[rustfmt::skip]
pub const STAYS: [Stay; 6] = [
    Stay { id: "pier", name: "Pier House", text: "Two rooms by the water", price: 84, old: 0, stars: 4.8, people: 312, at: (590., -60.), pictures: ["pier", "loft", "cabin"], badge: "New" },
    Stay { id: "mill", name: "Old Mill", text: "A whole mill in the fields", price: 61, old: 78, stars: 4.6, people: 128, at: (-1010., 700.), pictures: ["mill", "loft", "pier"], badge: "" },
    Stay { id: "loft", name: "Garden Loft", text: "Under the roof, quiet", price: 72, old: 0, stars: 4.9, people: 87, at: (-180., -300.), pictures: ["loft", "mill", "pier"], badge: "" },
    Stay { id: "cabin", name: "Fir Cabin", text: "A stove and many stars", price: 95, old: 0, stars: 4.7, people: 203, at: (-1500., -640.), pictures: ["cabin", "loft", "mill"], badge: "" },
    Stay { id: "quay", name: "Quay Rooms", text: "Above the fish market", price: 58, old: 0, stars: 4.2, people: 64, at: (470., 160.), pictures: ["quay", "loft", "pier"], badge: "" },
    Stay { id: "bell", name: "Bell Lane 4", text: "Close to the station", price: 49, old: 0, stars: 4.1, people: 41, at: (40., 40.), pictures: ["lane", "loft", "quay"], badge: "" },
];
impl Stay {
    pub fn place(&self) -> MapPlace {
        spot(self.at.0, self.at.1)
    }
    pub fn card(&self) -> PictureCard {
        let ready = |name: &&'static str| CardPicture::Ready(picture(name));
        let mut card = PictureCard::new(self.name)
            .with_pictures(self.pictures.iter().map(ready))
            .with_text(self.text)
            .with_price(format!("${}", self.price), "a night")
            .with_rating(self.stars, format!("{} people", self.people))
            .with_badge(self.badge)
            .with_saved(self.id == "loft");
        if self.old > 0 {
            card = card.with_old_price(format!("${}", self.old));
        }
        card
    }
}
/// The pins of all stays, and a few more in the old town that lie close together.
pub fn pins() -> Vec<MapPin> {
    let mut all: Vec<_> = STAYS
        .iter()
        .map(|s| MapPin::new(s.id, s.place(), s.name).with_text(format!("${}", s.price)))
        .collect();
    let more = [
        ("crane", "Crane Yard", 66, (420., 230.)),
        ("salt", "Salt Store", 71, (500., 300.)),
        ("rose", "Rose House", 54, (-60., -90.)),
        ("star", "Star Inn", 63, (110., -140.)),
        ("oak", "Oak Farm", 39, (-820., 980.)),
        ("north", "North Light", 88, (520., -1180.)),
    ];
    all.extend(more.map(|(id, name, price, (x, y))| {
        MapPin::new(id, spot(x, y), name).with_text(format!("${price}"))
    }));
    all
}
pub fn map() -> MapView {
    MapView::new(spot(40., 0.), 13.6)
        .with_streets(town(), ORIGIN)
        .with_limits(12., 18.)
        .with_pins(pins())
        .with_locate(true)
        .with_search("Search here")
        .with_credit("© The makers of Fern Bay")
}
/// The map as an app opens it: every stay and the farm in the part that nothing covers.
pub fn map_of_all() -> MapView {
    let mut map = map();
    let farm = spot(-820., 980.);
    map.show_all(STAYS.iter().map(Stay::place).chain([farm]));
    map
}

/// A map that says what was chosen on it.
pub struct Find {
    pub map: MapView,
    said: Text,
}
impl Parts for Find {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.map, &self.said]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.map, &mut self.said]
    }
}
pub fn find() -> Stage<Find> {
    let mut map = map().with_page_scrolling(true);
    map.set_chosen(Some("loft"));
    let parts = Find {
        map,
        said: Text::new("Choose a price, or a number to look closer."),
    };
    let play = |s: &mut Find, _| {
        let mut changed = false;
        while let Some(event) = s.map.take_event() {
            changed = true;
            let said = match event {
                MapEvent::Chosen(Some(id)) => match STAYS.iter().find(|x| x.id == id) {
                    Some(stay) => format!("{}. {}.", stay.name, stay.text),
                    None => "A house in the old town.".into(),
                },
                MapEvent::Together(ids) => format!("{} houses in one place.", ids.len()),
                MapEvent::Locate => {
                    s.map.set_here(Some((spot(-120., 120.), 140.)));
                    s.map.go_to(spot(-120., 120.), 15.);
                    "You are near the park.".into()
                }
                MapEvent::Search(area) => {
                    let inside = STAYS.iter().filter(|x| area.contains(x.place()));
                    format!("{} houses here.", inside.count())
                }
                _ => continue,
            };
            s.said.set_text(said);
        }
        changed
    };
    Stage::new(parts, play, |_| false)
}

/// A map with a pane that is pulled up over it.
pub fn pulled() -> PullUpSheet {
    let mut list = Column::new().with_gap(16.);
    for stay in &STAYS {
        let card = stay.card().with_layout(PictureLayout::Row);
        list = list.push_sized(card, Sizing::new(Length::Fill, Length::Shrink));
    }
    let list = Column::new()
        .with_gap(12.)
        .push(SectionTitle::new("6 houses in Fern Bay"))
        .push_sized(list, Sizing::new(Length::Fill, Length::Shrink));
    let list = Container::new(list).with_padding(Insets::symmetric(16., 8.));
    PullUpSheet::new(map_of_all(), Scrollable::new(list))
        .with_stops([
            SheetStop::Height(108.),
            SheetStop::Part(0.55),
            SheetStop::Full,
        ])
        .with_stop(1)
}
/// Something that wants all of a screen, in a frame of its own height.
pub struct Screen<W>(pub W, pub f32);
impl<W: Widget> Widget for Screen<W> {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        let high = if c.max_height.is_finite() {
            c.max_height
        } else {
            self.1
        };
        c.constrain(Size::new(c.max_width.min(900.), high))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.0.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.0.tick_interval_ms()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.0.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &rusty_gui::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.0.handle_accessibility_action(id, action, ctx)
    }
}

pub fn shelf() -> Shelf {
    let mut shelf = Shelf::new("Stay by the water")
        .with_action("Show all")
        .with_item_width(210.);
    for stay in &STAYS {
        shelf.add(stay.card().with_swipes(false));
    }
    shelf
}
/// The three ways a card lies, and one that waits and one that is gone.
pub fn cards() -> Column {
    let fill = || Sizing::new(Length::Fill, Length::Shrink);
    let [pier, mill, _, cabin, quay, bell] = &STAYS;
    let states = Grid::fitting(200.)
        .with_gap(16.)
        .push(pier.card())
        .push(mill.card().with_sold_out("Not free"))
        .push(bell.card().with_pictures([
            CardPicture::Loading,
            CardPicture::Loading,
            CardPicture::Missing,
        ]));
    let cover: Arc<ImageData> = picture("cabin");
    let cover = PictureCard::new(cabin.name)
        .with_picture(cover)
        .with_text("Three nights in the snow, with a stove, a sled and nobody else around")
        .with_price("$285", "for three nights")
        .with_rating(cabin.stars, "203 people")
        .with_badge("This week")
        .with_saved(true)
        .with_aspect(2.)
        .with_layout(PictureLayout::Cover);
    Column::new()
        .with_gap(24.)
        .push_sized(cover, fill())
        .push_sized(states, fill())
        .push_sized(quay.card().with_layout(PictureLayout::Row), fill())
}

/// Days with times like those of a real place: some full, some closed, one still on its way.
pub fn days(from: SimpleDate, count: i32) -> Vec<SlotDay> {
    let day = |i: i32| {
        let date = from.add_days(i);
        if date.weekday() == 0 {
            return SlotDay::new(date, []);
        }
        if i == 9 {
            return SlotDay::loading(date);
        }
        let full = |n: i32| i == 2 || (n * 7 + i * 5 + n * n) % 4 == 0 || i == 1 && n < 6;
        let hours = [9, 10, 11, 12, 13, 15, 16, 17, 18];
        let slots = hours.iter().zip(0..).map(|(hour, n)| {
            SlotTime::new(*hour, if n % 2 == 0 { 0 } else { 30 }).with_full(full(n))
        });
        SlotDay::new(date, slots)
    };
    (0..count).map(day).collect()
}
/// The day all examples begin on, so that the pictures stay the same.
pub fn today() -> SimpleDate {
    SimpleDate {
        year: 2027,
        month: 3,
        day: 8,
    }
}
pub struct Book {
    times: SlotPicker,
    said: Text,
}
impl Parts for Book {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.times, &self.said]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.times, &mut self.said]
    }
}
pub fn book() -> Stage<Book> {
    let times = SlotPicker::new(days(today(), 21))
        .with_waiting_list()
        .with_selected(today(), 12, 30);
    let parts = Book {
        times,
        said: Text::new("Choose a time. A taken one can call you."),
    };
    let play = |s: &mut Book, _| {
        let formats = rusty_gui::locale::current();
        if let Some(day) = s.times.take_load() {
            let slots = [9, 11, 14, 16].map(|hour| SlotTime::new(hour, 30));
            s.times.set_slots(day, slots);
        }
        let when = |(day, minute): (SimpleDate, u16)| {
            let day = formats.weekday_month_day(day);
            format!("{day}, {}", formats.minutes(minute))
        };
        if let Some((day, minute, waits)) = s.times.take_waiting() {
            let when = when((day, minute));
            s.said.set_text(if waits {
                format!("You hear from us when {when} is free.")
            } else {
                format!("You no longer wait for {when}.")
            });
            return true;
        }
        if s.times.take_change() {
            let said = s.times.selected().map(when);
            s.said.set_text(said.unwrap_or_default());
            return true;
        }
        false
    };
    Stage::new(parts, play, |s| s.times.wants_tick())
}

/// A tent in three colors and three sizes, of which some are gone.
pub fn tent() -> VariantPicker {
    let tone = |l: f32, h: f32| Color::from_oklch(rusty_gui::color::Oklch::new(l, 0.1, h));
    let colors = [
        VariantChoice::new("Moss").with_color(tone(0.6, 150.)),
        VariantChoice::new("Clay").with_color(tone(0.62, 40.)),
        VariantChoice::new("Sand").with_color(tone(0.8, 84.)),
        VariantChoice::new("Lake and sand")
            .with_color(tone(0.55, 236.))
            .with_color(tone(0.8, 84.)),
    ];
    let sizes = [
        ("1 person", ""),
        ("2 people", ""),
        ("3 people", "+ $40"),
        ("4 people", "+ $90"),
    ];
    let sizes = sizes.map(|(name, more)| VariantChoice::new(name).with_text(more));
    VariantPicker::new([
        VariantGroup::new("Color", colors),
        VariantGroup::new("Size", sizes),
        VariantGroup::of("Ground sheet", ["Without", "Light", "For winter"]),
    ])
    .with_stock(|at| !matches!(at, [0, 0, _] | [2, 3, _] | [1, 1, 2] | [3, 0..=1, _]))
    .with_selected(&[0, 1, 0])
}
pub struct Shop {
    pick: VariantPicker,
    said: Text,
}
impl Parts for Shop {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.pick, &self.said]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.pick, &mut self.said]
    }
}
pub fn choose() -> Stage<Shop> {
    let parts = Shop {
        pick: tent(),
        said: Text::new("Moss, 2 people, Without"),
    };
    let play = |s: &mut Shop, _| {
        let changed = s.pick.take_change();
        if changed {
            s.said.set_text(s.pick.selected_name());
        }
        changed
    };
    Stage::new(parts, play, |_| false)
}
/// The same with a choice that is gone.
pub fn gone() -> VariantPicker {
    tent().with_selected(&[0, 0, 0])
}

pub fn basket() -> Basket {
    Basket::new([
        BasketItem::new("tent", "Ridge tent for two", 18900)
            .with_text("Moss, light ground sheet")
            .with_picture(picture("tent"))
            .with_note("Only 2 left")
            .with_count(1, 2),
        BasketItem::new("lantern", "Camp lantern", 3450)
            .with_text("Clay")
            .with_picture(picture("lantern"))
            .with_count(2, 9),
        BasketItem::new("mug", "Enamel mug", 1200)
            .with_text("Lake")
            .with_picture(picture("mug"))
            .with_count(4, 24),
    ])
    .with_extra("To your door", 490)
    .with_extra("Spring week", -1500)
    .with_checkout("Check out")
    .with_start("Look around")
}

/// A card with nothing on it, and one that is almost filled in. Nobody owns this number: it is
/// the one that everybody tests with.
pub fn payment() -> PaymentField {
    PaymentField::new().with_name().with_today(today())
}
pub struct Pay {
    card: PaymentField,
    said: Text,
}
impl Parts for Pay {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.card, &self.said]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.card, &mut self.said]
    }
}
pub fn pay() -> Stage<Pay> {
    let parts = Pay {
        card: payment(),
        said: Text::new("Try 4242 4242 4242 4242. Nothing leaves this page."),
    };
    let play = |s: &mut Pay, _| {
        let complete = s.card.take_complete();
        if complete {
            s.said.set_text("Everything is there.");
        }
        complete
    };
    Stage::new(parts, play, |s| s.card.wants_tick())
}

/// A song that nobody wrote before.
const SONG: &str = "[00:08.00]The tide came in before the light
[00:12.20]and wrote its name across the sand
[00:16.60]I kept the lantern burning bright
[00:20.80]and held the morning in my hand
[00:25.40]
[00:31.00]So let it roll, let it roll
[00:34.60]over the harbor and home again
[00:39.00]Every wave has a story told
[00:43.20]every shore is a turning page
[00:47.80]
[00:52.00]The gulls went out beyond the pier
[00:56.20]and drew a circle on the blue
[01:00.60]I counted every passing year
[01:04.80]and every one came back to you
[01:09.40]So let it roll, let it roll
[01:13.00]over the harbor and home again";
/// A song that plays without a sound: its words, and a button that starts it.
pub struct Sing {
    lyrics: SyncedLyrics,
    play: Button,
    plays: bool,
    at: f64,
}
impl Parts for Sing {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.lyrics, &self.play]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.lyrics, &mut self.play]
    }
}
pub fn lyrics() -> SyncedLyrics {
    let mut lyrics = SyncedLyrics::new(LyricLine::from_lrc(SONG));
    lyrics.set_position(std::time::Duration::from_secs(35));
    lyrics
}
pub fn sing() -> Stage<Sing> {
    let parts = Sing {
        lyrics: lyrics().with_page_scrolling(true),
        play: Button::new("Play"),
        plays: false,
        at: 35.,
    };
    let play = |s: &mut Sing, dt: f32| {
        if s.plays {
            s.at += f64::from(dt) / 1000.;
        }
        if let Some(to) = s.lyrics.take_seek() {
            s.at = to.as_secs_f64();
        }
        if s.play.was_clicked() {
            s.plays = !s.plays;
            if s.at > 76. {
                s.at = 0.;
            }
            let at = std::time::Duration::from_secs_f64(s.at);
            s.lyrics.set_position(at);
            s.lyrics.set_playing(s.plays);
            s.play.set_label(if s.plays { "Pause" } else { "Play" });
            return true;
        }
        false
    };
    Stage::new(parts, play, |s| s.lyrics.wants_tick())
}

/// A house with two floors.
pub fn house() -> HouseModel {
    use Furniture::*;
    let ground = HouseFloor::new(
        "Ground floor",
        [
            HouseRoom::new("living", "Living room", (0., 0., 5.4, 4.2))
                .with_light(0.8)
                .with(Rug, (1.3, 1.2, 2.6, 1.9))
                .with(Sofa, (1.4, 0.15, 2.4, 0.95))
                .with(Table, (2., 1.7, 1.2, 0.75))
                .with(Shelf, (0.14, 1.2, 0.36, 1.8))
                .with(Plant, (4.6, 0.2, 0.6, 0.6)),
            HouseRoom::new("kitchen", "Kitchen", (5.4, 0., 3.8, 4.2))
                .with_light(0.5)
                .with_warmth(0.45)
                .with(Kitchen, (5.6, 0.14, 3.4, 0.65))
                .with(Table, (6.4, 2., 1.7, 1.)),
            HouseRoom::new("hall", "Hall", (0., 4.2, 3.4, 2.8))
                .with(Stairs, (0.14, 5.8, 2.4, 1.05)),
            HouseRoom::new("study", "Study", (3.4, 4.2, 5.8, 2.8))
                .with_light(1.)
                .with(Table, (7.7, 4.9, 0.8, 1.5))
                .with(Shelf, (4.2, 6.5, 2.2, 0.36))
                .with(Plant, (8.45, 6.25, 0.6, 0.6)),
        ],
    )
    .with_door(4.4, 4.2)
    .with_door(5.4, 3.2)
    .with_door(3.4, 5.)
    .with_door(1.4, 4.2);
    let upper = HouseFloor::new(
        "Upper floor",
        [
            HouseRoom::new("bed", "Bedroom", (0., 0., 4.8, 4.2))
                .with_light(0.35)
                .with_warmth(1.)
                .with(Rug, (1., 1.1, 2.9, 2.2))
                .with(Bed, (1.5, 0.15, 1.8, 2.1))
                .with(Plant, (4., 3.4, 0.6, 0.6)),
            HouseRoom::new("bath", "Bathroom", (4.8, 0., 4.4, 2.8))
                .with_light(0.9)
                .with_warmth(0.1)
                .with(Bath, (6.9, 0.2, 2.1, 0.95))
                .with(Shelf, (5., 0.14, 1., 0.36)),
            HouseRoom::new("child", "Child's room", (4.8, 2.8, 4.4, 4.2))
                .with_light(0.6)
                .with(Bed, (7.9, 5., 1.1, 1.85))
                .with(Rug, (5.5, 4., 1.9, 1.9))
                .with(Shelf, (5.2, 6.5, 1.8, 0.36)),
            HouseRoom::new("landing", "Landing", (0., 4.2, 4.8, 2.8))
                .with(Plant, (0.2, 6.2, 0.6, 0.6)),
        ],
    )
    .with_door(2.4, 4.2)
    .with_door(4.8, 5.6)
    .with_door(4.8, 1.2);
    HouseModel::new([ground, upper])
        .with_turn(32.)
        .with_room("living")
}
pub fn upstairs() -> HouseModel {
    house().with_floor(1).with_turn(215.).with_room("child")
}

pub fn ticket() -> TearTicket {
    TearTicket::new("Night train to the coast")
        .with_text("Fern Bay, platform 3")
        .with_fact("Date", "Fri, Mar 12")
        .with_fact("Leaves", "9:40 PM")
        .with_fact("Coach", "7")
        .with_fact("Berth", "21, by the window")
        .with_stub("Admit one")
        .with_code("https://example.com/t/7F3K-21")
}
/// A ticket at the door, and a button that prints a new one.
pub struct Door {
    ticket: TearTicket,
    again: Button,
}
impl Parts for Door {
    fn all(&self) -> Vec<&dyn Widget> {
        vec![&self.ticket, &self.again]
    }
    fn all_mut(&mut self) -> Vec<&mut dyn Widget> {
        vec![&mut self.ticket, &mut self.again]
    }
}
pub fn door() -> Stage<Door> {
    let parts = Door {
        ticket: ticket(),
        again: Button::new("New ticket"),
    };
    let play = |s: &mut Door, _| {
        if s.ticket.take_torn() {
            let when = rusty_gui::locale::current().time(21, 32);
            s.ticket
                .set_state(TicketState::Used(format!("Checked at {when}")));
            return true;
        }
        let again = s.again.was_clicked();
        if again {
            s.ticket.set_state(TicketState::Ready);
        }
        again
    };
    Stage::new(parts, play, |s| s.ticket.wants_tick())
}
/// One that was used and one that is over.
pub fn old_tickets() -> Column {
    let checked = rusty_gui::locale::current().time(21, 32);
    Column::new()
        .with_gap(16.)
        .push(ticket().with_state(TicketState::Used(format!("Checked at {checked}"))))
        .push(
            TearTicket::new("Evening at the mill")
                .with_text("Old Mill, big hall")
                .with_fact("Date", "Sat, Feb 6")
                .with_fact("Seat", "Row 4, 12")
                .with_stub("Admit two")
                .with_code("https://example.com/t/92QD-12")
                .with_hue(40.)
                .with_state(TicketState::Over("It was last month".into())),
        )
}

/// The app on one of its pages.
fn booking_at(page: usize) -> Screen<booking::Booking> {
    let mut theme = Theme::default_light();
    theme.motion.reduced = true;
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: false,
    };
    let app = booking::Booking::new().at_page(page, &ctx);
    Screen(app, 720.)
}

/// Every sample by the name the example takes, in the order the gallery shows them.
#[allow(clippy::type_complexity)]
pub const SAMPLES: [(&str, fn() -> Box<dyn Widget>); 18] = [
    ("map-view", || Box::new(find())),
    ("slot-picker", || Box::new(book())),
    ("picture-card", || Box::new(cards())),
    ("basket", || Box::new(basket())),
    ("tear-ticket", || Box::new(door())),
    ("house-model", || Box::new(house())),
    ("pull-up-sheet", || Box::new(Screen(pulled(), 560.))),
    ("shelf", || Box::new(shelf())),
    ("variant-picker", || Box::new(choose())),
    ("payment-field", || Box::new(pay())),
    ("synced-lyrics", || Box::new(sing())),
    ("variant-gone", || Box::new(gone())),
    ("house-upstairs", || Box::new(upstairs())),
    ("tickets-old", || Box::new(old_tickets())),
    ("booking-app", || Box::new(booking_at(0))),
    ("booking-stay", || Box::new(booking_at(1))),
    ("booking-pay", || Box::new(booking_at(2))),
    ("booking-ticket", || Box::new(booking_at(3))),
];
/// How many of them show each part once. The rest are other states of the same parts.
#[allow(dead_code)]
pub const MAIN: usize = 11;
/// The app alone.
#[allow(dead_code, clippy::type_complexity)]
pub const APP: [(&str, fn() -> Box<dyn Widget>); 1] = [SAMPLES[14]];
