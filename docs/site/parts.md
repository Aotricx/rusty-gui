# Parts of an app

Eleven parts for the screens that nearly every product has: find a place, choose a day, buy something, listen to a song, run a home. Each one works on a phone and on a desktop, by finger, mouse, keyboard and screen reader, and in light and dark.

They do the work on the screen and leave the rest to you. No part opens a connection or keeps data. What a person did is taken once with a `take_…` method after an event, and what you found out goes back with a `set_…` method. All words can be changed or translated with `with_words`.

```demo
route: parts
title: Parts of an app
size: l
caption: The gallery section, running here. Turn the house and press a lamp. Remove something from the basket and take it back. Pull the stub off the ticket.
```

| You want | Use |
| --- | --- |
| To show where things are | [`MapView`](#mapview) |
| A list that is pulled up over a map or a picture | [`PullUpSheet`](#pullupsheet) |
| A row of things to browse sideways | [`Shelf`](#shelf) |
| A house, a dish or a tent with its pictures | [`PictureCard`](#picturecard) |
| A day and a free time | [`SlotPicker`](#slotpicker) |
| A color, a size and what is left of them | [`VariantPicker`](#variantpicker) |
| What will be bought, and the total | [`Basket`](#basket) |
| A payment card | [`PaymentField`](#paymentfield) |
| The words of a song while it plays | [`SyncedLyrics`](#syncedlyrics) |
| A home with its lamps | [`HouseModel`](#housemodel) |
| A ticket that is used up at the door | [`TearTicket`](#tearticket) |

## A whole app from these parts

This one books a house by the water: a map, a time to arrive, a basket, a card and a ticket for the door. It has about 300 lines and draws nothing itself. `PageStack` moves from page to page.

```demo
route: booking
title: Booking app
size: l
caption: Press a price on the map or a house in the list. For the card, 4242 4242 4242 4242 with any later month and any code will do. Nothing leaves this page.
```

[`examples/gallery/parts/booking.rs`](../../examples/gallery/parts/booking.rs) has all of it. Start it with `cargo run --release --example parts -- --widget booking-app`.

## MapView

A map to move and to look closer at, with pins that hold a price or a sign. Pins that would cover each other become one circle with their number, and a press on it goes nearer until they part.

```shot
name: widget-map-view
frame: window
alt: A town by the sea with prices as pins. One is chosen, and two circles say that three houses lie close together
```

```rust
use rusty_gui::{MapEvent, MapPin, MapPlace, MapView};

let square = MapPlace::new(52.52, 13.405);
let mut map = MapView::new(square, 13.)
    .with_tiles(19)
    .with_credit("© Your map service")
    .with_pins([
        MapPin::new("mill", square, "Old Mill").with_text("$61"),
        MapPin::new("pier", MapPlace::new(52.51, 13.43), "Pier House").with_text("$84"),
    ])
    .with_search("Search here");

for tile in map.take_tiles() {
    // Load the picture of this tile in the background, then call
    // `map.set_tile(tile, picture)`, or `map.fail_tile(tile)` without a connection.
    println!("{}/{}/{}", tile.zoom, tile.x, tile.y);
}
while let Some(event) = map.take_event() {
    match event {
        MapEvent::Chosen(Some(id)) => println!("show {id}"),
        MapEvent::Search(area) => println!("look inside {area:?}"),
        _ => {}
    }
}
```

- **The land.** `with_tiles` asks for the square pictures that most map services offer, only for what can be seen. Bring your own service and name its makers with `with_credit`. `with_streets` draws a `StreetMap` of your own instead, without any connection, such as the plan of a fair or a campus.
- **By hand.** Drag, use the wheel or two fingers, or press twice. The map glides to places it is sent to with `go_to` and `show_all`.
- **In a page.** Add `with_page_scrolling(true)` for a map that lies in a page. The page then scrolls past it, and two fingers or the buttons move closer.
- **Where am I.** `with_locate(true)` shows a button. Answer `MapEvent::Locate` with `set_here(Some((place, meters)))`. The app asks the person first.
- **Keyboard.** The arrow keys move the map, + and − look closer and farther. Tab goes to the pins from left to right.

## PullUpSheet

A bottom sheet: a pane with a list that rests low, half open or open, over a map or a picture. On a wide window it stands beside it.

```shot
name: widget-pull-up-sheet
frame: window
alt: A map with a pane pulled up over half of it that lists six houses
```

```rust
use rusty_gui::{PullUpSheet, Scrollable, SheetStop, Text};

let mut sheet = PullUpSheet::new(Text::new("The map"), Scrollable::new(Text::new("The list")))
    .with_stops([SheetStop::Height(108.), SheetStop::Part(0.55), SheetStop::Full])
    .with_stop(1);
sheet.set_stop(0); // out of the way, for instance after a press on the map

if let Some(stop) = sheet.take_change() {
    println!("it rests at {stop}");
}
```

- **One finger is enough.** Anywhere on the pane it pulls it up. Once the pane is open the same movement scrolls the list, and pulls the pane down again when the list is at its start.
- **What lies behind** knows how much of it is covered. A `MapView` keeps its middle and its buttons above the pane.
- **Keyboard.** The grip takes the arrow keys, Home, End and Enter.

## Shelf

A carousel: things in a row that goes on sideways. A finger throws it, and it comes to rest at the start of a card. With a mouse, two buttons at the title go on by as many as fit.

```shot
name: widget-shelf
frame: window
alt: Stay by the water, a row of houses with their pictures. The third is cut off at the edge and two buttons go on
```

```rust
use rusty_gui::{PictureCard, Shelf};

let mut shelf = Shelf::new("Stay by the water")
    .with_action("Show all")
    .with_item_width(210.);
for name in ["Pier House", "Old Mill", "Garden Loft"] {
    shelf.add(PictureCard::new(name).with_swipes(false));
}
if shelf.take_action() {
    println!("open the whole list");
}
```

Any widget can stand in it. Give picture cards `with_swipes(false)`, so that a finger moves the row and not the pictures of one card.

## PictureCard

Something to choose by its picture: swipe through the pictures, save it with the heart, press it to open. It stands as a tile, lies in a row or carries its words on the picture.

```shot
name: widget-picture-card
frame: window
alt: A wide picture of a cabin in the snow with its price on it, three cards below, one of them sold out and one still loading, and a small one in a row
```

```rust
use rusty_gui::{CardPicture, PictureCard, PictureLayout};

let mut card = PictureCard::new("Pier House")
    .with_pictures([CardPicture::Loading, CardPicture::Loading])
    .with_text("Two rooms by the water")
    .with_price("$84", "a night")
    .with_old_price("$96")
    .with_rating(4.8, "312 people")
    .with_badge("New")
    .with_saved(false)
    .with_layout(PictureLayout::Tall);

if card.was_opened() {
    println!("show the house");
}
if let Some(saved) = card.take_saved() {
    println!("keep this: {saved}");
}
```

- **Pictures** come later with `set_picture(index, CardPicture::Ready(picture))`. Until then the card keeps their room, so nothing jumps. `CardPicture::Missing` shows a calm sign.
- **Sold out.** `with_sold_out("Not free")` pales the picture and says why.
- **A heart** is there as soon as `with_saved` says whether the thing is saved.

## SlotPicker

Days in a strip and the free times of the chosen one, in the morning, the afternoon and the evening. Dots below a day tell how much is free before anybody presses it.

```shot
name: widget-slot-picker
frame: window
alt: Two weeks in a strip with one day chosen, and its times below. Taken times are crossed out
```

```rust
use rusty_gui::{SimpleDate, SlotTime, SlotDay, SlotPicker};

let monday = SimpleDate { year: 2027, month: 3, day: 8 };
let mut times = SlotPicker::new([
    SlotDay::new(monday, [SlotTime::new(9, 0).with_full(true), SlotTime::new(10, 30)]),
    SlotDay::loading(monday.add_days(1)),
])
.with_waiting_list();

if let Some(day) = times.take_load() {
    // Ask your service, then `set_slots(day, slots)` or `set_failed(day)`.
    println!("{day:?} was opened and has no times yet");
}
if times.take_change() {
    if let Some((day, minute)) = times.selected() {
        println!("{day:?} at minute {minute}");
    }
}
```

- **A day without times** offers the next one that has some. A day whose times did not arrive offers to try again.
- **Waiting list.** With `with_waiting_list()` a taken time can be pressed, and `take_waiting()` says for which one a person wants to hear from you.
- **Changing the day** keeps the time that was chosen until another one is.
- **Keyboard.** The arrow keys go through the days, also beyond those that can be seen, and through the times.

## VariantPicker

One choice from each group, such as color, size and extras, with what is sold out in each combination. When space is short, the whole stock notice wraps above the alternatives.

```shot
name: widget-variant-picker
frame: window
alt: Four colors, four sizes and three ground sheets. Two sizes are crossed out for the chosen color
```

```rust
use rusty_gui::{Color, VariantChoice, VariantGroup, VariantPicker};

let mut tent = VariantPicker::new([
    VariantGroup::new("Color", [
        VariantChoice::new("Moss").with_color(Color::rgb(0x5c, 0x8a, 0x64)),
        VariantChoice::new("Clay").with_color(Color::rgb(0xb0, 0x6c, 0x55)),
    ]),
    VariantGroup::of("Size", ["1 person", "2 people"]),
])
.with_stock(|at| at != [0, 0]) // moss for one person is gone
.with_selected(&[0, 1]);

assert_eq!(tent.selected_name(), "Moss, 2 people");
if tent.take_change() && tent.is_available() {
    println!("change the picture and the price");
}
```

What is sold out can still be pressed, since somebody may want exactly that. The picker then says so and offers up to three combinations close to it that are there. Colors always come with their name, and `with_picture` shows a material.

## Basket

The cart of a shop, with what will be bought: more, less, remove and take back, and a total whose digits roll to the new sum. An item without a picture gives the whole row to its details and quantity controls. The name and options wrap. A note that does not fit beside the quantity wraps below it.

```shot
name: widget-basket
frame: window
alt: A tent, two lanterns and four mugs with their prices, a discount, the total and a button to check out
```

```rust
use rusty_gui::{Basket, BasketChange, BasketItem};

let mut basket = Basket::new([
    BasketItem::new("tent", "Ridge tent for two", 18_900)
        .with_text("Moss")
        .with_note("Only 2 left")
        .with_count(1, 2),
    BasketItem::new("mug", "Enamel mug", 1_200).with_count(4, 24),
])
.with_extra("To your door", 490)
.with_checkout("Check out");
assert_eq!(basket.total(), 24_190);

while let Some(change) = basket.take_change() {
    if let BasketChange::Count(id, count) = change {
        println!("{id} is now {count}");
    }
}
if basket.take_checkout() {
    println!("go on to the payment");
}
```

- **Prices** are whole cents, so sums never come out a cent wrong. `with_money` writes them in another currency.
- **Removed by mistake?** The line stays with the word Undo until the next thing is changed. Nobody has to answer a question first.
- **Empty.** The basket says so and shows the button of `with_start`, if you gave one.

## PaymentField

Number, date and code of a payment card, with a picture of the card that fills in and turns around for the code.

```shot
name: widget-payment-field
frame: window
alt: An empty payment card above the fields for number, date, code and name
```

```rust
use rusty_gui::{PaymentField, SimpleDate};

let mut card = PaymentField::new()
    .with_name()
    .with_today(SimpleDate { year: 2027, month: 3, day: 8 });

// When the button that pays is pressed: shows what is missing and goes there.
if let Some(paid) = card.check() {
    println!("hand it to the payment service: {} digits", paid.number.len());
    card.clear();
}
```

- **Typing.** Digits are grouped as on the card, and the keyboard goes on to the next field by itself. A number can be pasted with spaces or lines. Backspace in an empty field goes back.
- **Mistakes** are said in words when a field is left, not while it is typed: a wrong digit, a date that has passed, a code that is too short.
- **Care.** Neither the field nor the card shows its number in a log, and nothing is kept after `clear()`. Hand the number straight to the service that takes the payment. Most of them ask you to use their own form in a web page, so read their rules first.

## SyncedLyrics

The words of a song that follow it. A press on a line takes the song there. Whoever scrolls ahead is left alone until they press “Back to the song”.

```shot
name: widget-synced-lyrics
frame: window
alt: Lines of a song. The one that is sung now is bright and the others are paler the further away they are
```

```rust
use rusty_gui::{LyricLine, SyncedLyrics};
use std::time::Duration;

let song = "[00:08.00]The tide came in before the light\n[00:12.20]and wrote its name across the sand";
let mut lyrics = SyncedLyrics::new(LyricLine::from_lrc(song));
lyrics.set_position(Duration::from_secs(13));
lyrics.set_playing(true);
assert_eq!(lyrics.current().map(|i| lyrics.lines()[i].text()), Some("and wrote its name across the sand"));

if let Some(at) = lyrics.take_seek() {
    println!("play from {at:?}");
}
```

- **Files.** `LyricLine::from_lrc` reads the usual `.lrc` files, with several times for one line and a shift for all of them. `LyricLine::new(time, text).with_translation(…)` puts a second language below.
- **In step.** Call `set_position` whenever your player tells where it is. In between the widget counts on by itself, so the player need not be asked for every frame.
- **Breaks** without words show three dots that fill until the singing goes on.

## HouseModel

A house cut open, to turn with a finger. A press in a room switches its lamp, and its light falls on the floor, the walls and the ground outside. The slider below dims it.

```shot
name: widget-house-model
frame: window
alt: A house seen from above with four furnished rooms. The lamps are lit in different colors and the names of the rooms float above them
```

```rust
use rusty_gui::{Furniture, HouseEvent, HouseFloor, HouseModel, HouseRoom};

// Places are in meters: from the left, from the back, wide, deep.
let mut house = HouseModel::new([HouseFloor::new("Ground floor", [
    HouseRoom::new("living", "Living room", (0., 0., 5.4, 4.2))
        .with_light(0.8)
        .with(Furniture::Sofa, (1.4, 0.15, 2.4, 0.95)),
    HouseRoom::new("kitchen", "Kitchen", (5.4, 0., 3.8, 4.2))
        .with_warmth(0.4)
        .with(Furniture::Kitchen, (5.6, 0.14, 3.4, 0.65)),
])
.with_door(5.4, 3.2)])
.with_turn(32.)
.with_room("living");

while let Some(event) = house.take_event() {
    if let HouseEvent::Light(room, level) = event {
        println!("set the lamp in {room} to {level}");
    }
}
house.set_light("kitchen", 1.); // somebody used the switch on the wall
```

- **Floors.** Give more than one and buttons at the side change between them. The one above lifts off.
- **Night.** `with_night` and `set_night` go from day, 0, to night, 1. In a dark theme it starts at night.
- **Without turning.** Each room is also a button with its name, so the keyboard and a screen reader reach every lamp. The arrow keys turn the house.

## TearTicket

A ticket whose stub is really torn off. Whoever checks it pulls, and it gives way hole by hole. A pull that stops too early closes again, so nobody uses up a ticket in their pocket.

```shot
name: widget-tear-ticket
frame: window
alt: A train ticket with date, time, coach and berth. A line of holes divides it from a stub with a code
```

```rust
use rusty_gui::{TearTicket, TicketState};

let mut ticket = TearTicket::new("Night train to the coast")
    .with_text("Fern Bay, platform 3")
    .with_fact("Date", "Fri, Mar 12")
    .with_fact("Leaves", "9:40 PM")
    .with_stub("Admit one")
    .with_code("https://example.com/t/7F3K-21");

if ticket.take_torn() {
    // Tell the service at the door first. Without an answer the ticket can be given back:
    // `ticket.set_state(TicketState::Ready)`.
    ticket.set_state(TicketState::Used("Checked at 9:32 PM".into()));
}
```

- **On a phone** the stub hangs below the ticket, and the finger goes along the line of holes. A phone that can do so ticks with each hole.
- **Keyboard.** Enter tears it slowly, and Escape stops it on the way.
- **The code** on the stub is drawn dark on light in every theme, since readers need that. On a ticket that is over it is too pale to be read.
- **It is a picture of a ticket, not the proof.** Whether a ticket is valid is for your service to know.

## Try them

```sh
cargo run --release --example parts
cargo run --release --example parts -- --widget house-model
cargo run --release --example gallery -- --section parts
```

[`examples/gallery/parts.rs`](../../examples/gallery/parts.rs) has the samples of this page.
