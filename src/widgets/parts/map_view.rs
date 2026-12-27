//! A map to drag and to zoom, with pins that gather when they come close.
use super::*;
use crate::{
    input::CursorIcon,
    overlay::covered_below,
    platform::{Haptic, haptic},
    scene::ImageData,
    widgets::glance::{
        StreetMap,
        street_map::{MapEye, Names, paint_map},
    },
};
use std::{
    collections::{HashMap, VecDeque},
    f64::consts::{PI, TAU},
    sync::Arc,
};

/// The way around the earth in meters.
const AROUND: f64 = 40_075_016.686;
/// The side of a tile in logical pixels at its own zoom.
const SIDE: f64 = 256.;
/// How many tiles stay in memory.
const KEPT: usize = 384;

const CLOSER: usize = 1;
const FARTHER: usize = 2;
const LOCATE: usize = 3;
const SEARCH: usize = 4;
const RETRY: usize = 5;
const PINS: usize = 1_000;
const GROUPS: usize = 1_000_000;

/// A place on the earth in degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MapPlace {
    /// Degrees north, south of the equator below zero.
    pub lat: f64,
    /// Degrees east, west of Greenwich below zero.
    pub lon: f64,
}
impl MapPlace {
    /// A place. What is no place becomes the nearest one.
    #[must_use]
    pub fn new(lat: f64, lon: f64) -> Self {
        let sane = |v: f64| if v.is_finite() { v } else { 0. };
        Self {
            // The map ends where it would become a square.
            lat: sane(lat).clamp(-85.05, 85.05),
            lon: (sane(lon) + 180.).rem_euclid(360.) - 180.,
        }
    }
    /// How far it is to `other` in meters, as a bird flies.
    #[must_use]
    pub fn distance_to(self, other: Self) -> f64 {
        let (a, b) = (self.lat.to_radians(), other.lat.to_radians());
        let (up, over) = (b - a, (other.lon - self.lon).to_radians());
        let h = (up * 0.5).sin().powi(2) + a.cos() * b.cos() * (over * 0.5).sin().powi(2);
        AROUND / PI * h.sqrt().min(1.).asin()
    }
    /// On a square that holds the whole earth, from 0 to 1.
    fn on_world(self) -> (f64, f64) {
        let here = Self::new(self.lat, self.lon);
        let s = here.lat.to_radians().sin();
        let y = 0.5 - ((1. + s) / (1. - s)).ln() / (4. * PI);
        (here.lon / 360. + 0.5, y)
    }
    fn of_world((x, y): (f64, f64)) -> Self {
        let lat = ((0.5 - y) * TAU).sinh().atan().to_degrees();
        Self::new(lat, (x.rem_euclid(1.) - 0.5) * 360.)
    }
}

/// The part of the earth a [`MapView`] shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapArea {
    /// The lower left corner.
    pub south_west: MapPlace,
    /// The upper right corner.
    pub north_east: MapPlace,
}
impl MapArea {
    /// Whether `place` lies inside, also where the area reaches over the date line.
    #[must_use]
    pub fn contains(&self, place: MapPlace) -> bool {
        let (a, b) = (self.south_west, self.north_east);
        let inside = if a.lon <= b.lon {
            (a.lon..=b.lon).contains(&place.lon)
        } else {
            place.lon >= a.lon || place.lon <= b.lon
        };
        inside && (a.lat..=b.lat).contains(&place.lat)
    }
}

/// The address of one square picture of a map, as nearly every map service counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MapTile {
    /// Zero shows the earth on one tile, and each step twice as much detail.
    pub zoom: u8,
    /// From the date line to the east.
    pub x: u32,
    /// From the north to the south.
    pub y: u32,
}

/// A mark on a [`MapView`].
#[derive(Clone, Debug)]
pub struct MapPin {
    id: String,
    place: MapPlace,
    name: String,
    text: String,
    icon: Option<IconName>,
    seen: bool,
}
impl MapPin {
    /// A pin. The name is read aloud, and shown by you when it is chosen.
    #[must_use]
    pub fn new(id: impl Into<String>, place: MapPlace, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            place,
            name: name.into(),
            text: String::new(),
            icon: None,
            seen: false,
        }
    }
    /// A few letters on the pin, such as a price.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// A sign on the pin.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    /// The person has looked at it already. It steps back a little.
    #[must_use]
    pub fn with_seen(mut self, seen: bool) -> Self {
        self.seen = seen;
        self
    }
    fn spoken(&self) -> String {
        if self.text.is_empty() {
            self.name.clone()
        } else {
            format!("{}, {}", self.name, self.text)
        }
    }
}

/// What a person did with a [`MapView`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum MapEvent {
    /// Chose a pin, or none.
    Chosen(Option<String>),
    /// Pressed pins that lie at the same place, however near one looks. Show them in a list.
    Together(Vec<String>),
    /// Moved the map, which has come to rest here.
    Moved(MapArea),
    /// Asked to search here. Only with [`MapView::with_search`].
    Search(MapArea),
    /// Asked where they are. Answer with [`MapView::set_here`].
    Locate,
}

/// The words of a [`MapView`].
#[derive(Clone, Debug)]
pub struct MapWords {
    /// What the map is called for a screen reader.
    pub map: String,
    /// The button that zooms in.
    pub closer: String,
    /// The button that zooms out.
    pub farther: String,
    /// The button that goes to the person.
    pub locate: String,
    /// Said for pins that gathered, `{}` is their number.
    pub together: String,
    /// Shown when pictures of the map did not come.
    pub missing: String,
    /// The button that asks for them again.
    pub retry: String,
}
impl Default for MapWords {
    fn default() -> Self {
        Self {
            map: "Map".into(),
            closer: "Zoom in".into(),
            farther: "Zoom out".into(),
            locate: "Show where I am".into(),
            together: "{} places close together".into(),
            missing: "Part of the map is missing".into(),
            retry: "Try again".into(),
        }
    }
}

/// Where the map is looked at from: a place of the world, and how near.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Eye {
    x: f64,
    y: f64,
    zoom: f64,
}
impl Eye {
    /// Pixels for the whole world.
    fn scale(self) -> f64 {
        SIDE * self.zoom.exp2()
    }
    /// The eye that shows `world` where it is now, with another zoom.
    fn nearer(self, world: (f64, f64), zoom: f64) -> Self {
        let k = (self.zoom - zoom).exp2();
        Self {
            x: world.0 + (self.x - world.0) * k,
            y: world.1 + (self.y - world.1) * k,
            zoom,
        }
    }
    /// On the way to `to`. A place that stays under the pointer while zooming stays there all the way.
    fn toward(self, to: Self, k: f64) -> Self {
        let zoom = self.zoom + (to.zoom - self.zoom) * k;
        let (a, b, now) = ((-self.zoom).exp2(), (-to.zoom).exp2(), (-zoom).exp2());
        let k = if (a - b).abs() < 1e-12 * a {
            k
        } else {
            (now - a) / (b - a)
        };
        let over = (to.x - self.x + 0.5).rem_euclid(1.) - 0.5;
        Self {
            x: self.x + over * k,
            y: self.y + (to.y - self.y) * k,
            zoom,
        }
    }
}

#[derive(Debug)]
enum Tile {
    Asked,
    Failed,
    Ready(Arc<ImageData>, u64),
}
/// Pins in one place on the screen.
#[derive(Clone, Debug)]
struct Group {
    pins: Vec<usize>,
    at: (f64, f64),
}
/// Where a pin is drawn now, and how much of it.
#[derive(Clone, Copy, Debug)]
struct Shown {
    at: (f64, f64),
    seen: f32,
    large: f32,
}
#[derive(Clone, Copy, Debug)]
struct Drag {
    from: Point,
    last: Point,
    moved: bool,
}

/// A map that a person drags, zooms and looks for places on.
///
/// The picture of the land comes from you: tiles of a map service, or streets, parks and water
/// as shapes. Nothing is loaded from anywhere by itself. Pins with a price or a sign gather into
/// a number when they come close to each other and fly apart again when one looks closer.
///
/// ```
/// use rusty_gui::{MapEvent, MapPin, MapPlace, MapView};
///
/// let mut map = MapView::new(MapPlace::new(54.32, 10.14), 13.)
///     .with_pins([
///         MapPin::new("pier", MapPlace::new(54.325, 10.15), "Pier House").with_text("$84"),
///         MapPin::new("mill", MapPlace::new(54.31, 10.12), "Old Mill").with_text("$61"),
///     ])
///     .with_tiles(18)
///     .with_credit("© The makers of the map");
///
/// // After an event, and after a frame:
/// while let Some(event) = map.take_event() {
///     if let MapEvent::Chosen(Some(id)) = event {
///         println!("show the card of {id}");
///     }
/// }
/// for tile in map.take_tiles() {
///     // Load it in the background, then set_tile(tile, picture) or fail_tile(tile).
///     println!("{}/{}/{}", tile.zoom, tile.x, tile.y);
/// }
/// ```
#[derive(Debug)]
pub struct MapView {
    id: WidgetId,
    bounds: Rect,
    eye: Eye,
    flight: Option<(Eye, Eye, Animated<f32>)>,
    limits: [f64; 2],
    pins: Vec<MapPin>,
    groups: Vec<Group>,
    /// For which zoom, room and pins they were gathered.
    gathered: Option<(i64, u64, Option<usize>)>,
    shown: Vec<Shown>,
    revision: u64,
    chosen: Option<String>,
    /// What to show at once as soon as the size is known.
    wish: Option<Vec<(f64, f64)>>,
    events: VecDeque<MapEvent>,
    /// The finest tiles there are, or none when the map is not made of tiles.
    finest: Option<u8>,
    tiles: HashMap<MapTile, Tile>,
    wanted: Vec<MapTile>,
    clock: u64,
    streets: Option<(StreetMap, MapPlace)>,
    names: Names,
    route: Vec<(f64, f64)>,
    here: Option<(MapPlace, f64)>,
    locates: bool,
    search: Option<String>,
    /// The person has moved it since the last search.
    away: bool,
    /// It moved, and what it shows has not been told.
    untold: bool,
    buttons: bool,
    page: bool,
    credit: String,
    clear: Insets,
    /// How much of the lower end a pane or the system lies over.
    covered: f32,
    words: MapWords,
    controls: Controls,
    drag: Option<Drag>,
    fingers: bool,
    pinched: bool,
    lively: bool,
}
impl MapView {
    /// A map with `center` in its middle. Zoom 0 shows the earth, 12 a town and 17 a few houses.
    #[must_use]
    pub fn new(center: MapPlace, zoom: f32) -> Self {
        let (x, y) = center.on_world();
        let limits = [2., 19.];
        let zoom = f64::from(if zoom.is_finite() { zoom } else { 12. });
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            eye: Eye {
                x,
                y,
                zoom: zoom.clamp(limits[0], limits[1]),
            },
            flight: None,
            limits,
            pins: Vec::new(),
            groups: Vec::new(),
            gathered: None,
            shown: Vec::new(),
            revision: 0,
            chosen: None,
            wish: None,
            events: VecDeque::new(),
            finest: None,
            tiles: HashMap::new(),
            wanted: Vec::new(),
            clock: 0,
            streets: None,
            names: Names::default(),
            route: Vec::new(),
            here: None,
            locates: false,
            search: None,
            away: false,
            untold: false,
            buttons: true,
            page: false,
            credit: String::new(),
            clear: Insets::ZERO,
            covered: 0.,
            words: MapWords::default(),
            controls: Controls::default(),
            drag: None,
            fingers: false,
            pinched: false,
            lively: true,
        }
    }
    /// The marks on the map.
    #[must_use]
    pub fn with_pins(mut self, pins: impl IntoIterator<Item = MapPin>) -> Self {
        self.set_pins(pins);
        self
    }
    /// Draws the land from tiles, the finest of which have this zoom, 18 or 19 at most services.
    /// [`Self::take_tiles`] says which are needed.
    #[must_use]
    pub fn with_tiles(mut self, finest: u8) -> Self {
        self.finest = Some(finest.min(22));
        self.limits[1] = f64::from(finest.min(22)) + 1.;
        self
    }
    /// Draws the land from shapes in meters east and south of `origin`. Good for a town, a campus
    /// or a fair, and it needs no network.
    #[must_use]
    pub fn with_streets(mut self, streets: StreetMap, origin: MapPlace) -> Self {
        self.streets = Some((streets, origin));
        self
    }
    /// How far out and how near one can look.
    #[must_use]
    pub fn with_limits(mut self, farthest: f32, nearest: f32) -> Self {
        let far = f64::from(farthest).clamp(0., 22.);
        self.limits = [far, f64::from(nearest).clamp(far, 23.)];
        self.eye.zoom = self.eye.zoom.clamp(self.limits[0], self.limits[1]);
        self
    }
    /// A way across the map.
    #[must_use]
    pub fn with_route(mut self, places: impl IntoIterator<Item = MapPlace>) -> Self {
        self.set_route(places);
        self
    }
    /// Who made the map. Most map services ask for it.
    #[must_use]
    pub fn with_credit(mut self, credit: impl Into<String>) -> Self {
        self.credit = credit.into();
        self
    }
    /// A button that goes to where the person is. Without a place from [`Self::set_here`] a press
    /// asks for it with [`MapEvent::Locate`].
    #[must_use]
    pub fn with_locate(mut self, locate: bool) -> Self {
        self.locates = locate;
        self
    }
    /// A button that appears when the map was moved, such as "Search here".
    #[must_use]
    pub fn with_search(mut self, label: impl Into<String>) -> Self {
        self.search = Some(label.into());
        self
    }
    /// Whether the buttons to zoom are there. Leave them where people cannot pinch.
    #[must_use]
    pub fn with_buttons(mut self, buttons: bool) -> Self {
        self.buttons = buttons;
        self
    }
    /// The map is a part of a page that scrolls. One finger and the wheel go on scrolling the page.
    /// Two fingers move the map, and Ctrl with the wheel zooms it.
    #[must_use]
    pub fn with_page_scrolling(mut self, page: bool) -> Self {
        self.page = page;
        self
    }
    /// Room at the edges that something else covers. A [`PullUpSheet`](crate::PullUpSheet) in
    /// front of the map does this by itself.
    #[must_use]
    pub fn with_clear(mut self, clear: Insets) -> Self {
        self.clear = clear;
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: MapWords) -> Self {
        self.words = words;
        self
    }
    /// The words of the button that appears when the map was moved, or no such button.
    pub fn set_search(&mut self, label: Option<String>) {
        self.search = label;
    }
    /// Other marks. The one that is chosen stays it when it is still there.
    pub fn set_pins(&mut self, pins: impl IntoIterator<Item = MapPin>) {
        let old: HashMap<String, Shown> = std::mem::take(&mut self.pins)
            .into_iter()
            .map(|p| p.id)
            .zip(std::mem::take(&mut self.shown))
            .collect();
        self.pins = pins.into_iter().collect();
        self.shown = self
            .pins
            .iter()
            .map(|p| {
                old.get(&p.id).copied().unwrap_or(Shown {
                    at: p.place.on_world(),
                    seen: if old.is_empty() { 1. } else { 0. },
                    large: 0.,
                })
            })
            .collect();
        self.revision += 1;
        if let Some(id) = &self.chosen {
            if !self.pins.iter().any(|p| p.id == *id) {
                self.chosen = None;
            }
        }
    }
    /// Another way across the map, or none.
    pub fn set_route(&mut self, places: impl IntoIterator<Item = MapPlace>) {
        self.route = places.into_iter().map(MapPlace::on_world).collect();
    }
    /// Where the person is, and how sure that is in meters.
    pub fn set_here(&mut self, here: Option<(MapPlace, f64)>) {
        self.here = here;
    }
    /// Chooses a pin and brings it into view, or none.
    pub fn set_chosen(&mut self, id: Option<&str>) {
        self.chosen = id
            .filter(|id| self.pins.iter().any(|p| p.id == *id))
            .map(String::from);
        self.reveal();
    }
    /// The pin that is chosen.
    #[must_use]
    pub fn chosen(&self) -> Option<&str> {
        self.chosen.as_deref()
    }
    /// The place in the middle.
    #[must_use]
    pub fn center(&self) -> MapPlace {
        let eye = self.goal();
        MapPlace::of_world((eye.x, eye.y))
    }
    /// How near the map is looked at.
    #[must_use]
    pub fn zoom(&self) -> f32 {
        self.goal().zoom as f32
    }
    /// What can be seen, without what [`Self::with_clear`] covers.
    #[must_use]
    pub fn area(&self) -> MapArea {
        let r = self.room();
        let at = |x, y| MapPlace::of_world(self.world(Point::new(x, y)));
        MapArea {
            south_west: at(r.x, r.bottom()),
            north_east: at(r.right(), r.y),
        }
    }
    /// Flies to a place.
    pub fn go_to(&mut self, place: MapPlace, zoom: f32) {
        let (x, y) = place.on_world();
        let zoom = f64::from(zoom).clamp(self.limits[0], self.limits[1]);
        self.wish = None;
        self.fly(Eye { x, y, zoom });
    }
    /// Shows all of these places at once.
    pub fn show_all(&mut self, places: impl IntoIterator<Item = MapPlace>) {
        let all: Vec<_> = places.into_iter().map(MapPlace::on_world).collect();
        self.fit(&all);
        if self.bounds.is_empty() {
            self.wish = Some(all);
        }
    }
    /// The next thing a person did.
    pub fn take_event(&mut self) -> Option<MapEvent> {
        self.events.pop_front()
    }
    /// The tiles that are needed and were not asked for yet, the middle of the map first.
    pub fn take_tiles(&mut self) -> Vec<MapTile> {
        std::mem::take(&mut self.wanted)
    }
    /// The picture of a tile.
    pub fn set_tile(&mut self, tile: MapTile, picture: Arc<ImageData>) {
        self.clock += 1;
        self.tiles.insert(tile, Tile::Ready(picture, self.clock));
        let ready = |t: &Tile| matches!(t, Tile::Ready(..));
        if self.tiles.values().filter(|t| ready(t)).count() > KEPT {
            let mut ages: Vec<_> = self
                .tiles
                .iter()
                .filter_map(|(k, t)| match t {
                    Tile::Ready(_, age) => Some((*age, *k)),
                    _ => None,
                })
                .collect();
            ages.sort_unstable();
            for (_, old) in &ages[..KEPT / 8] {
                self.tiles.remove(old);
            }
        }
    }
    /// A tile did not come. The map says so and offers to try again.
    pub fn fail_tile(&mut self, tile: MapTile) {
        self.tiles.insert(tile, Tile::Failed);
    }

    /// The part nothing covers.
    fn room(&self) -> Rect {
        let r = self.bounds;
        let below = self.clear.bottom.max(self.covered);
        // Under a pane that is pulled up nearly all the way the map stays where it was.
        let below = below.min(r.height * 0.6);
        r.inset(Insets {
            bottom: below,
            ..self.clear
        })
    }
    fn goal(&self) -> Eye {
        self.flight.as_ref().map_or(self.eye, |f| f.1)
    }
    fn world(&self, p: Point) -> (f64, f64) {
        let (o, k) = (self.room().center(), self.eye.scale());
        (
            self.eye.x + f64::from(p.x - o.x) / k,
            self.eye.y + f64::from(p.y - o.y) / k,
        )
    }
    fn screen(&self, (x, y): (f64, f64)) -> Point {
        let (o, k) = (self.room().center(), self.eye.scale());
        let over = (x - self.eye.x + 0.5).rem_euclid(1.) - 0.5;
        Point::new(o.x + (over * k) as f32, o.y + ((y - self.eye.y) * k) as f32)
    }
    fn hold(&mut self) {
        self.eye.x = self.eye.x.rem_euclid(1.);
        self.eye.y = self.eye.y.clamp(0., 1.);
    }
    fn fly(&mut self, to: Eye) {
        if !self.lively || self.bounds.is_empty() {
            self.eye = to;
            self.hold();
            self.flight = None;
            return;
        }
        if to != self.eye {
            let k = Animated::new(0., Pace::Slow, Easing::EaseOutCubic);
            self.flight = Some((self.eye, to, k));
        }
    }
    fn fit(&mut self, all: &[(f64, f64)]) {
        let Some(first) = all.first() else {
            return;
        };
        let near = |x: f64| first.0 + (x - first.0 + 0.5).rem_euclid(1.) - 0.5;
        let (mut a, mut b) = (*first, *first);
        for (x, y) in all {
            a = (a.0.min(near(*x)), a.1.min(*y));
            b = (b.0.max(near(*x)), b.1.max(*y));
        }
        let room = if self.bounds.is_empty() {
            Size::new(320., 320.)
        } else {
            self.room().size()
        };
        // Pins need some room around their place.
        let wide = f64::from((room.width - 96.).max(48.));
        let high = f64::from((room.height - 112.).max(48.));
        let zoom = (wide / (b.0 - a.0).max(1e-9))
            .min(high / (b.1 - a.1).max(1e-9))
            .log2()
            - SIDE.log2();
        self.fly(Eye {
            x: ((a.0 + b.0) * 0.5).rem_euclid(1.),
            y: (a.1 + b.1) * 0.5,
            zoom: zoom.clamp(self.limits[0], self.limits[1].min(17.)),
        });
    }
    fn look_from(&mut self, at: Point, zoom: f64, glide: bool) {
        let zoom = zoom.clamp(self.limits[0], self.limits[1]);
        let to = self.eye.nearer(self.world(at), zoom);
        if glide {
            self.fly(to);
        } else {
            self.flight = None;
            self.eye = to;
            self.hold();
        }
        self.told_later();
    }
    fn pan(&mut self, d: Point) {
        self.flight = None;
        let k = self.eye.scale();
        self.eye.x += f64::from(d.x) / k;
        self.eye.y += f64::from(d.y) / k;
        self.hold();
        self.told_later();
    }
    fn told_later(&mut self) {
        self.untold = true;
        self.away = true;
    }
    /// Brings the chosen pin into view when it is not.
    fn reveal(&mut self) {
        let Some(i) = self.chosen_index() else {
            return;
        };
        if self.bounds.is_empty() {
            return;
        }
        let at = self.pins[i].place.on_world();
        let edge = Insets::symmetric(56., 64.);
        if !self.room().inset(edge).contains(self.screen(at)) {
            let zoom = self.goal().zoom;
            self.fly(Eye {
                x: at.0,
                y: at.1,
                zoom,
            });
            self.untold = true;
        }
    }
    fn chosen_index(&self) -> Option<usize> {
        let id = self.chosen.as_ref()?;
        self.pins.iter().position(|p| p.id == *id)
    }
    /// The plate of a pin and the size of its words.
    fn plate(&self, i: usize, t: &Theme) -> Size {
        let pin = &self.pins[i];
        let high = t.control_heights.xs + t.spacing.s1;
        if pin.text.is_empty() {
            return Size::new(high, high);
        }
        let size = t.type_scale.label;
        let words = font::measure_text(&pin.text, size, FontWeight::SemiBold).width;
        let sign = if pin.icon.is_some() {
            t.spacing.s4 + t.spacing.s1
        } else {
            0.
        };
        let wide = (words + sign + t.spacing.s2 * 2.).ceil();
        Size::new(wide.max(high), high)
    }
    /// Puts pins together that would cover each other at the zoom that is flown to.
    fn gather(&mut self, t: &Theme) {
        let zoom = (self.goal().zoom * 2.).round();
        let key = (zoom as i64, self.revision, self.chosen_index());
        if self.gathered == Some(key) {
            return;
        }
        let first = self.gathered.replace(key).is_none();
        let k = SIDE * (zoom * 0.5).exp2();
        let place: Vec<_> = self.pins.iter().map(|p| p.place.on_world()).collect();
        let mut all: Vec<_> = (0..self.pins.len())
            .filter(|i| Some(*i) != key.2)
            .map(|i| Group {
                pins: vec![i],
                at: place[i],
            })
            .collect();
        // A group lies elsewhere than its pins and may cover others, so it is done again.
        for _ in 0..4 {
            all.sort_by(|a, b| a.at.0.total_cmp(&b.at.0));
            // What each covers in pixels: its middle, half its width, its upper and lower end.
            let boxes: Vec<_> = all
                .iter()
                .map(|g| {
                    let (x, y) = (g.at.0 * k, g.at.1 * k);
                    if let [i] = g.pins[..] {
                        let size = self.plate(i, t);
                        let foot = y - f64::from(t.spacing.s1_5);
                        let high = f64::from(size.height);
                        (x, f64::from(size.width) * 0.5, foot - high, foot)
                    } else {
                        let half = f64::from(self.group_side(g, t)) * 0.5;
                        (x, half, y - half, y + half)
                    }
                })
                .collect();
            let widest = boxes.iter().fold(0_f64, |w, b| w.max(b.1));
            let mut merged = false;
            for n in 0..all.len() {
                if all[n].pins.is_empty() {
                    continue;
                }
                let own = boxes[n];
                for m in n + 1..all.len() {
                    let other = boxes[m];
                    let over = other.0 - own.0;
                    if over > own.1 + widest {
                        break;
                    }
                    if over < own.1 + other.1 && own.2 < other.3 && other.2 < own.3 {
                        let more = std::mem::take(&mut all[m].pins);
                        merged |= !more.is_empty();
                        all[n].pins.extend(more);
                    }
                }
            }
            if !merged {
                break;
            }
            all.retain(|g| !g.pins.is_empty());
            for g in &mut all {
                let n = g.pins.len() as f64;
                let sum =
                    |f: fn(&(f64, f64)) -> f64| g.pins.iter().map(|p| f(&place[*p])).sum::<f64>();
                g.at = (sum(|p| p.0) / n, sum(|p| p.1) / n);
            }
        }
        all.retain(|g| g.pins.len() > 1);
        self.groups = all;
        if first || !self.lively {
            self.settle(1.);
        }
    }
    /// Takes the pins a part of the way to where they belong.
    fn settle(&mut self, k: f32) {
        let chosen = self.chosen_index();
        let mut aims: Vec<_> = self
            .pins
            .iter()
            .enumerate()
            .map(|(i, p)| (p.place.on_world(), 1., f32::from(chosen == Some(i))))
            .collect();
        for g in &self.groups {
            for i in &g.pins {
                aims[*i] = (g.at, 0., 0.);
            }
        }
        for (now, (at, seen, large)) in self.shown.iter_mut().zip(aims) {
            let part = |now: f32, to: f32| {
                let next = now + (to - now) * k;
                if (next - to).abs() < 0.01 { to } else { next }
            };
            now.seen = part(now.seen, seen);
            now.large = part(now.large, large);
            let far = f64::from(k);
            now.at.0 += (at.0 - now.at.0) * far;
            now.at.1 += (at.1 - now.at.1) * far;
            if now.seen == seen {
                now.at = at;
            }
        }
    }
    fn unsettled(&self) -> bool {
        let chosen = self.chosen_index();
        let mut hidden = vec![false; self.pins.len()];
        for i in self.groups.iter().flat_map(|g| &g.pins) {
            hidden[*i] = true;
        }
        self.shown.iter().enumerate().any(|(i, s)| {
            s.seen != f32::from(!hidden[i]) || s.large != f32::from(chosen == Some(i))
        })
    }
    /// The tiles of the picture at the zoom that fits, with their places.
    fn cover(&self) -> Vec<(MapTile, Rect)> {
        let Some(finest) = self.finest else {
            return Vec::new();
        };
        let zoom = self.eye.zoom.round().clamp(0., f64::from(finest));
        let many = zoom.exp2();
        let r = self.bounds;
        let (from, to) = (
            self.world(Point::new(r.x, r.y)),
            self.world(Point::new(r.right(), r.bottom())),
        );
        let o = self.room().center();
        let at = |v: f64, eye: f64, o: f32| f64::from(o) + (v / many - eye) * self.eye.scale();
        let rows =
            (from.1 * many).floor().max(0.) as i64..=(to.1 * many).floor().min(many - 1.) as i64;
        let columns = (from.0 * many).floor() as i64..=(to.0 * many).floor() as i64;
        let mut all = Vec::new();
        for y in rows {
            for x in columns.clone() {
                let (left, top) = (at(x as f64, self.eye.x, o.x), at(y as f64, self.eye.y, o.y));
                let right = at(x as f64 + 1., self.eye.x, o.x);
                let below = at(y as f64 + 1., self.eye.y, o.y);
                // On whole pixels, or a fine line would show between two of them.
                let whole = |v: f64| ((v * 2.).round() * 0.5) as f32;
                let tile = MapTile {
                    zoom: zoom as u8,
                    x: x.rem_euclid(many as i64) as u32,
                    y: y as u32,
                };
                let (x, y) = (whole(left), whole(top));
                let place = Rect::new(x, y, whole(right) - x, whole(below) - y);
                all.push((tile, place));
            }
        }
        let far = |r: &Rect| (r.center().x - o.x).hypot(r.center().y - o.y);
        all.sort_by(|a, b| far(&a.1).total_cmp(&far(&b.1)));
        all
    }
    /// Asks for what is missing.
    fn ask(&mut self) {
        for (tile, _) in self.cover() {
            self.clock += 1;
            match self.tiles.get_mut(&tile) {
                Some(Tile::Ready(_, age)) => *age = self.clock,
                Some(_) => {}
                None => {
                    self.tiles.insert(tile, Tile::Asked);
                    self.wanted.push(tile);
                }
            }
        }
    }
    fn missing(&self) -> bool {
        self.finest.is_some()
            && self
                .cover()
                .iter()
                .any(|(tile, _)| matches!(self.tiles.get(tile), Some(Tile::Failed)))
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        let Act::Press(key) = act else {
            return;
        };
        let middle = self.room().center();
        match key {
            CLOSER => self.look_from(middle, (self.goal().zoom + 1.).round(), true),
            FARTHER => self.look_from(middle, (self.goal().zoom - 1.).round(), true),
            LOCATE => match self.here {
                Some((place, _)) => {
                    let (x, y) = place.on_world();
                    let zoom = self.goal().zoom.max(15.).min(self.limits[1]);
                    self.fly(Eye { x, y, zoom });
                    self.told_later();
                }
                None => self.events.push_back(MapEvent::Locate),
            },
            SEARCH => {
                self.away = false;
                self.events.push_back(MapEvent::Search(self.area()));
            }
            RETRY => {
                self.tiles.retain(|_, t| !matches!(t, Tile::Failed));
            }
            key if key >= GROUPS => {
                let Some(group) = self.groups.get(key - GROUPS).cloned() else {
                    return;
                };
                let all: Vec<_> = group
                    .pins
                    .iter()
                    .map(|i| self.pins[*i].place.on_world())
                    .collect();
                let apart = all
                    .iter()
                    .map(|p| (p.0 - all[0].0).abs().max((p.1 - all[0].1).abs()))
                    .fold(0., f64::max);
                // At the nearest zoom they would still cover each other.
                if apart * SIDE * self.limits[1].min(17.).exp2() < 40. {
                    let ids = group.pins.iter().map(|i| self.pins[*i].id.clone());
                    self.events.push_back(MapEvent::Together(ids.collect()));
                } else {
                    self.fit(&all);
                    self.told_later();
                }
            }
            key => {
                let Some(pin) = self.pins.get(key.wrapping_sub(PINS)) else {
                    return;
                };
                self.chosen = Some(pin.id.clone());
                haptic(Haptic::Selection);
                self.events.push_back(MapEvent::Chosen(self.chosen.clone()));
                self.reveal();
            }
        }
    }
    /// Where the floating buttons are.
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let room = self.room();
        let edge = if ctx.compact { s.s3 } else { s.s4 };
        let focus = self.controls.focused();
        self.controls.start();
        let mut seen: Vec<_> = (0..self.pins.len())
            .filter(|i| !self.groups.iter().any(|g| g.pins.contains(i)))
            .collect();
        let place = |i: &usize| self.screen(self.pins[*i].place.on_world());
        seen.sort_by(|a, b| place(a).x.total_cmp(&place(b).x));
        let least = if ctx.compact {
            t.control_heights.touch
        } else {
            t.control_heights.xs
        };
        // The chosen one lies above the others.
        let chosen = self.chosen_index();
        let mut marks = Vec::new();
        for i in seen {
            let at = place(&i);
            if room.contains_half_open(at) {
                let r = reach(self.pin_rect(i, at, t), least);
                marks.push((PINS + i, r, self.pins[i].spoken(), chosen == Some(i)));
            }
        }
        marks.sort_by_key(|m| !m.3);
        for (key, r, name, on) in marks {
            self.controls.add(key, r, name, Deed::Pick(on), true);
        }
        for (n, g) in self.groups.iter().enumerate() {
            let at = self.screen(g.at);
            if room.contains_half_open(at) {
                let side = self.group_side(g, t);
                let name = self.words.together.replace("{}", &g.pins.len().to_string());
                let r = Rect::new(at.x - side * 0.5, at.y - side * 0.5, side, side);
                self.controls
                    .add(GROUPS + n, reach(r, least), name, Deed::Press, true);
            }
        }
        let side = if ctx.compact {
            t.control_heights.touch
        } else {
            t.control_heights.lg
        };
        let mut y = room.bottom() - edge;
        let x = room.right() - edge - side;
        let gap = s.touch_gap;
        let mut disc = |controls: &mut Controls, key, name: &str, on| {
            y -= side;
            if y > room.y + side {
                controls.add(key, Rect::new(x, y, side, side), name, Deed::Press, on);
            }
            y -= gap;
        };
        let zoom = self.goal().zoom;
        if self.buttons {
            let words = &self.words;
            let least = zoom > self.limits[0] + 0.01;
            let most = zoom < self.limits[1] - 0.01;
            disc(&mut self.controls, FARTHER, &words.farther, least);
            disc(&mut self.controls, CLOSER, &words.closer, most);
        }
        if self.locates {
            disc(&mut self.controls, LOCATE, &self.words.locate, true);
        }
        let missing = self.missing();
        let words = match &self.search {
            _ if missing => Some((RETRY, self.words.retry.clone())),
            Some(words) if self.away => Some((SEARCH, words.clone())),
            _ => None,
        };
        if let Some((key, words)) = words {
            let size = (t.type_scale.copy, FontWeight::Medium);
            let mut wide = font::measure_text(&words, size.0, size.1).width;
            if key == RETRY {
                let why = &self.words.missing;
                wide += font::measure_text(why, size.0, FontWeight::Regular).width + s.s2;
            }
            let wide = (wide + s.s4 * 2.).ceil().min(room.width - edge * 2.);
            let r = Rect::new(
                room.center().x - wide * 0.5,
                room.y + edge,
                wide,
                ctx.control_height(),
            );
            self.controls.add(key, r, words, Deed::Press, true);
        }
        if focus.is_some_and(|k| !self.controls.has(k)) {
            self.controls.set_focus(None);
        }
    }
    fn pin_rect(&self, i: usize, at: Point, t: &Theme) -> Rect {
        let size = self.plate(i, t);
        let k = 1. + 0.12 * self.shown[i].large;
        let (w, h) = (size.width * k, size.height * k);
        Rect::new(at.x - w * 0.5, at.y - h - t.spacing.s1_5, w, h)
    }
    fn group_side(&self, g: &Group, t: &Theme) -> f32 {
        let least = t.control_heights.md;
        least + (g.pins.len() as f32).log10() * t.spacing.s3
    }
    fn paint_land(&self, c: &mut Canvas<'_>, t: &Theme) {
        let r = self.bounds;
        c.fill_rect(r, t.palette.surface_sunken);
        if let Some((streets, origin)) = &self.streets {
            let (x, y) = origin.on_world();
            let meters = AROUND * origin.lat.to_radians().cos();
            let at = Point::new(
                (((self.eye.x - x + 0.5).rem_euclid(1.) - 0.5) * meters) as f32,
                ((self.eye.y - y) * meters) as f32,
            );
            let eye = MapEye {
                center: at,
                anchor: self.room().center(),
                scale: (self.eye.scale() / meters) as f32,
                turn: 0.,
                window: r,
            };
            let nowhere = (Point::new(f32::MIN, f32::MIN), 0.);
            let live = crate::widgets::glance::GlanceState::Live;
            paint_map(c, streets, &eye, (&self.names, r, nowhere), &[], &live, t);
        }
        for (tile, place) in self.cover() {
            let mut at = (tile, place);
            // Until it is there, a part of a coarser one stands in for it.
            for _ in 0..6 {
                if let Some(Tile::Ready(picture, _)) = self.tiles.get(&at.0) {
                    c.draw_shared_image(picture, at.1, place, CornerRadii::ZERO, 1.);
                    break;
                }
                if at.0.zoom == 0 {
                    break;
                }
                let (tile, r) = at;
                let (right, low) = ((tile.x % 2) as f32, (tile.y % 2) as f32);
                at = (
                    MapTile {
                        zoom: tile.zoom - 1,
                        x: tile.x / 2,
                        y: tile.y / 2,
                    },
                    Rect::new(
                        r.x - right * r.width,
                        r.y - low * r.height,
                        r.width * 2.,
                        r.height * 2.,
                    ),
                );
            }
        }
    }
    fn paint_way(&self, c: &mut Canvas<'_>, t: &Theme) {
        let (p, s) = (&t.palette, t.spacing);
        if self.route.len() > 1 {
            let line: Vec<_> = self.route.iter().map(|q| self.screen(*q)).collect();
            let near = self.bounds.inflate(s.s8);
            line::stroke(c, &line, (s.s2, false), p.surface, near);
            line::stroke(c, &line, (s.s1 + s.s0_5 * 0.5, false), p.accent, near);
        }
        if let Some((place, sure)) = self.here {
            let at = self.screen(place.on_world());
            let meters = AROUND * place.lat.to_radians().cos();
            let halo = (sure * self.eye.scale() / meters) as f32;
            if halo > s.s2 {
                c.fill_circle(
                    at,
                    halo.min(self.bounds.width * 2.),
                    p.info.with_alpha(0.14),
                );
            }
            c.fill_circle(at, s.s2 + t.border_width() * 2., paper(t));
            c.fill_circle(at, s.s1_5, p.info);
        }
    }
    fn paint_pin(&self, c: &mut Canvas<'_>, i: usize, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let (pin, now) = (&self.pins[i], self.shown[i]);
        if now.seen <= 0.01 {
            return;
        }
        let at = self.screen(now.at);
        let r = self.pin_rect(i, at, t);
        if c.current_clip().intersection(&r.inflate(s.s4)).is_none() {
            return;
        }
        let look = self.controls.look(self.id, PINS + i, ctx);
        let on = self.chosen.as_deref() == Some(pin.id.as_str());
        let (fill, ink) = match () {
            () if on => (p.accent, p.accent_text),
            () if pin.seen => (plate(look, p.surface, t), p.muted),
            () => (plate(look, p.surface_overlay, t), p.text),
        };
        let paint = |c: &mut Canvas<'_>| {
            let round = CornerRadii::all(r.height * 0.5);
            c.draw_elevation_shadow(r, round, 2, t.mode);
            let edge = t.border_width();
            let tip = |grow: f32| {
                let (half, y) = (s.s1_5 + grow, r.bottom() - s.s1);
                [
                    Point::new(at.x - half, y),
                    Point::new(at.x + half, y),
                    Point::new(at.x, at.y + grow),
                ]
            };
            let rim = if on { p.accent } else { p.border_strong };
            c.fill_polygon(&tip(edge), rim);
            c.fill_rounded_rect(
                r.inflate(edge),
                CornerRadii::all(r.height * 0.5 + edge),
                rim,
            );
            c.fill_polygon(&tip(0.), fill);
            c.fill_rounded_rect(r, round, fill);
            let side = s.s4;
            if pin.text.is_empty() {
                let icon = pin.icon.unwrap_or(IconName::Pin);
                draw_icon(c, middle(r, side), icon, t.focus_width * 0.75, ink);
                return;
            }
            let mut words = r.inset(Insets::symmetric(s.s2, 0.));
            if let Some(icon) = pin.icon {
                let at = Rect::new(words.x, r.center().y - side * 0.5, side, side);
                draw_icon(c, at, icon, t.focus_width * 0.75, ink);
                words.x += side + s.s1;
                words.width -= side + s.s1;
            }
            let size = t.type_scale.label;
            // Measured without the ellipsis: the plate was made for these words.
            words.width += s.s1;
            words.x -= s.s0_5;
            line_label(c, words, &pin.text, size, FontWeight::SemiBold, ink, true);
        };
        if now.seen < 1. {
            c.draw_with_opacity(r.inflate(s.s6), now.seen, paint);
        } else {
            paint(c);
        }
        if look.focus {
            let round = CornerRadii::all(r.height * 0.5);
            ring(c, r, round, look, t);
        }
    }
    fn paint_group(&self, c: &mut Canvas<'_>, n: usize, ctx: &UiContext<'_>) {
        let (t, p) = (ctx.theme, &ctx.theme.palette);
        let g = &self.groups[n];
        // It comes as the pins that make it go.
        let there = g
            .pins
            .iter()
            .map(|i| self.shown[*i].seen)
            .fold(0., f32::max);
        let seen = 1. - there;
        if seen <= 0.01 {
            return;
        }
        let (at, side) = (
            self.screen(g.at),
            self.group_side(g, t) * (0.7 + 0.3 * seen),
        );
        let r = Rect::new(at.x - side * 0.5, at.y - side * 0.5, side, side);
        if c.current_clip().intersection(&r.inflate(side)).is_none() {
            return;
        }
        let look = self.controls.look(self.id, GROUPS + n, ctx);
        let round = CornerRadii::all(side * 0.5);
        let dark = p.neutral_scale.step(12);
        let fill = match look {
            Look { press: true, .. } => dark.mix(p.surface, 0.3),
            Look { hover: true, .. } => dark.mix(p.surface, 0.15),
            _ => dark,
        };
        c.fill_circle(at, side * 0.5 + t.spacing.s1, fill.with_alpha(0.22 * seen));
        c.fill_rounded_rect(r, round, fill.with_alpha(seen));
        ring(c, r, round, look, t);
        let ink = ink_on(fill, t).with_alpha(seen);
        let count = g.pins.len().to_string();
        let size = t.type_scale.copy;
        line_label(c, r, &count, size, FontWeight::SemiBold, ink, true);
    }
    fn paint_buttons(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        for (key, icon) in [
            (CLOSER, Some(IconName::Plus)),
            (FARTHER, Some(IconName::Minus)),
            (LOCATE, None),
        ] {
            if !self.controls.has(key) {
                continue;
            }
            let (r, look) = (
                self.controls.rect(key),
                self.controls.look(self.id, key, ctx),
            );
            let faint = !self.controls.enabled(key);
            disc(c, r, look, t, |c, r, ink| {
                let ink = if faint { p.border_strong } else { ink };
                let width = t.focus_width * 0.75;
                match icon {
                    Some(icon) => draw_icon(c, r, icon, width, ink),
                    None => cross_hair(c, r, width, ink, self.here.is_some()),
                }
            });
        }
        for key in [SEARCH, RETRY] {
            if !self.controls.has(key) {
                continue;
            }
            let (r, look) = (
                self.controls.rect(key),
                self.controls.look(self.id, key, ctx),
            );
            let round = CornerRadii::all(r.height * 0.5);
            c.draw_elevation_shadow(r, round, 2, t.mode);
            c.fill_rounded_rect(r, round, plate(look, p.surface_overlay, t));
            c.stroke_rounded_rect(r, round, t.border_width(), p.border);
            ring(c, r, round, look, t);
            let size = t.type_scale.copy;
            let inner = r.inset(Insets::symmetric(s.s4, 0.));
            if key == SEARCH {
                let words = self.search.as_deref().unwrap_or_default();
                line_label(c, inner, words, size, FontWeight::Medium, p.text, true);
                continue;
            }
            let wide = font::measure_text(&self.words.retry, size, FontWeight::Medium).width;
            let wide = (wide.ceil() + 1.).min(inner.width);
            let why = Rect {
                width: (inner.width - wide - s.s2).max(0.),
                ..inner
            };
            let missing = &self.words.missing;
            line_label(c, why, missing, size, FontWeight::Regular, p.muted, false);
            let again = Rect::new(inner.right() - wide, r.y, wide, r.height);
            let (words, weight) = (&self.words.retry, FontWeight::Medium);
            line_label(c, again, words, size, weight, p.accent_ink, false);
        }
        if !self.credit.is_empty() {
            let size = t.type_scale.meta;
            let wide = font::measure_text(&self.credit, size, FontWeight::Regular).width;
            let (wide, high) = ((wide + s.s2 * 2.).ceil(), font::line_height(size));
            let room = self.room();
            let r = Rect::new(
                room.x + s.s1,
                room.bottom() - high - s.s1,
                wide.min(room.width * 0.7),
                high,
            );
            c.fill_rounded_rect(r, CornerRadii::all(t.radii.xs), p.surface.with_alpha(0.86));
            let inner = r.inset(Insets::symmetric(s.s2, 0.));
            line_label(
                c,
                inner,
                &self.credit,
                size,
                FontWeight::Regular,
                p.text,
                false,
            );
        }
    }
    /// The keys of the map itself.
    fn key(&mut self, key: Key) -> bool {
        let r = self.room();
        let step = |x: f32, y: f32| Point::new(x * r.width * 0.25, y * r.height * 0.25);
        let d = match key {
            Key::ArrowLeft => step(-1., 0.),
            Key::ArrowRight => step(1., 0.),
            Key::ArrowUp => step(0., -1.),
            Key::ArrowDown => step(0., 1.),
            Key::Character('+' | '=') => {
                self.look_from(r.center(), self.goal().zoom + 0.5, false);
                return true;
            }
            Key::Character('-' | '_') => {
                self.look_from(r.center(), self.goal().zoom - 0.5, false);
                return true;
            }
            Key::Escape if self.chosen.is_some() => {
                self.chosen = None;
                self.events.push_back(MapEvent::Chosen(None));
                return true;
            }
            _ => return false,
        };
        self.pan(d);
        true
    }
    fn zoom_wheel(&mut self, pos: Point, by: f32) {
        // A notch of a wheel is about 100 pixels.
        let by = f64::from(by.clamp(-240., 240.)) / 240.;
        self.look_from(pos, self.eye.zoom - by, false);
    }
    fn on_map(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        let inside = |p: Point| self.bounds.contains_half_open(p);
        match *e {
            Event::ScrollPhase { pos, phase } => {
                use crate::ScrollPhase::{Began, MomentumBegan};
                self.pinched = false;
                self.fingers = inside(pos) && matches!(phase, Began | MomentumBegan);
                None
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if inside(pos) => {
                if modifiers.ctrl || modifiers.meta {
                    self.zoom_wheel(pos, delta_y);
                } else if self.pinched || (self.fingers && !self.page) {
                    self.pan(Point::new(delta_x, delta_y));
                } else if self.page {
                    return None;
                } else {
                    self.zoom_wheel(pos, delta_y);
                }
                Some(DONE)
            }
            Event::Magnify { pos, delta } if inside(pos) => {
                self.pinched = true;
                let by = f64::from((1. + delta).max(0.1)).log2();
                self.look_from(pos, self.eye.zoom + by, false);
                Some(DONE)
            }
            Event::MultiClick { pos, count: 2, .. } | Event::SmartMagnify { pos }
                if inside(pos) =>
            {
                self.drag = None;
                self.look_from(pos, self.goal().zoom + 1., true);
                Some(DONE)
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if inside(pos) => {
                self.pinched = false;
                self.flight = None;
                self.drag = Some(Drag {
                    from: pos,
                    last: pos,
                    moved: false,
                });
                self.controls.set_focus(None);
                Some(EventResponse {
                    request_focus: true,
                    ..DONE
                })
            }
            Event::PointerMove(pos) => {
                if let Some(mut drag) = self.drag {
                    let far = (pos.x - drag.from.x).hypot(pos.y - drag.from.y);
                    if !drag.moved && far < ctx.theme.spacing.s1 {
                        return Some(DONE);
                    }
                    self.pan(line::sub(drag.last, pos));
                    drag.last = pos;
                    drag.moved = true;
                    self.drag = Some(drag);
                    return Some(EventResponse {
                        cursor: Some(CursorIcon::Grabbing),
                        ..DONE
                    });
                }
                None
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let drag = self.drag.take()?;
                let still = !drag.moved && pos != Point::new(-1., -1.);
                if still && self.chosen.take().is_some() {
                    self.events.push_back(MapEvent::Chosen(None));
                }
                Some(DONE)
            }
            Event::KeyDown { key, .. }
                if ctx.is_focused(self.id)
                    && (self.controls.focused().is_none() || key == Key::Escape) =>
            {
                self.key(key).then_some(DONE)
            }
            _ => None,
        }
    }
}
/// The sign for where one is.
fn cross_hair(c: &mut Canvas<'_>, r: Rect, width: f32, ink: Color, known: bool) {
    let (o, half) = (r.center(), r.width * 0.5);
    let round = CornerRadii::all(half * 0.7);
    c.stroke_rounded_rect(middle(r, half * 1.4), round, width, ink);
    for way in [(0., -1.), (1., 0.), (0., 1.), (-1., 0.)] {
        let at = |k: f32| Point::new(o.x + way.0 * half * k, o.y + way.1 * half * k);
        c.draw_line(at(0.7), at(1.05), width, ink);
    }
    if known {
        c.fill_circle(o, half * 0.3, ink);
    }
}
impl Widget for MapView {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let side = ctx.theme.spacing.s8 * 10.;
        let wide = if c.max_width.is_finite() {
            c.max_width
        } else {
            side * 1.5
        };
        let high = if c.max_height.is_finite() && !self.page {
            c.max_height
        } else {
            side
        };
        c.constrain(Size::new(wide, high))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let first = self.bounds.is_empty();
        self.bounds = r;
        self.covered = covered_below(r);
        if first && !r.is_empty() {
            // Now that its size is known it starts where the chosen pin can be seen.
            self.lively = false;
            if let Some(all) = self.wish.take() {
                self.fit(&all);
            }
            let told = self.untold;
            self.reveal();
            self.untold = told;
        }
        self.lively = !ctx.theme.motion.reduced;
        if !self.lively {
            if let Some((_, to, _)) = self.flight.take() {
                self.eye = to;
                self.hold();
            }
        }
        self.gather(ctx.theme);
        self.ask();
        self.arrange(ctx);
        let p = &ctx.theme.palette;
        let role = if self.page {
            AccessRole::ScrollArea
        } else {
            AccessRole::Document
        };
        LayoutNode::new(self.id, &self.words.map, WidgetRole::Control, r)
            .with_clip_policy(crate::ClipPolicy::ScrollViewport)
            .with_overlap_policy(crate::OverlapPolicy::AllowIntentional)
            .with_contrast(p.text, p.surface_overlay, false)
            .with_semantics(Semantics::new(role).named(&self.words.map))
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        c.push_clip(self.bounds);
        self.paint_land(c, ctx.theme);
        self.paint_way(c, ctx.theme);
        let chosen = self.chosen_index();
        // From the north to the south, so that the nearer one is in front.
        let mut order: Vec<_> = (0..self.pins.len())
            .filter(|i| Some(*i) != chosen)
            .collect();
        order.sort_by(|a, b| self.shown[*a].at.1.total_cmp(&self.shown[*b].at.1));
        for i in order {
            self.paint_pin(c, i, ctx);
        }
        for n in 0..self.groups.len() {
            self.paint_group(c, n, ctx);
        }
        if let Some(i) = chosen {
            self.paint_pin(c, i, ctx);
        }
        self.paint_buttons(c, ctx);
        c.pop_clip();
        if ctx.is_focus_visible(self.id) && self.controls.focused().is_none() {
            let t = ctx.theme;
            let edge = Insets::all(t.focus_width + t.focus_offset);
            let r = self.bounds.inset(edge);
            let round = CornerRadii::all(t.radii.sm);
            c.draw_focus_ring(r, round, t.focus_width, 0., t.palette.focus);
        }
    }
    fn wants_tick(&self) -> bool {
        self.flight.is_some()
            || self.untold && self.drag.is_none()
            || self.lively && self.unsettled()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = *e {
            let mut moved = false;
            if let Some((from, to, mut k)) = self.flight {
                k.set_target(1., &ctx.theme.motion);
                k.advance(dt_ms, &ctx.theme.motion);
                self.eye = from.toward(to, f64::from(k.value()));
                self.flight = (k.value() < 1.).then_some((from, to, k));
                self.hold();
                moved = true;
            } else if self.untold && self.drag.is_none() && !self.fingers {
                self.untold = false;
                self.events.push_back(MapEvent::Moved(self.area()));
                moved = true;
            }
            if self.unsettled() {
                self.settle(1. - line::lag(dt_ms, &ctx.theme.motion));
                moved = true;
            }
            return EventResponse {
                needs_repaint: moved,
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        // What floats above the map comes first.
        let own = matches!(e, Event::KeyDown { .. }) || self.drag.is_some();
        let mut response = None;
        if own {
            response = self.on_map(e, ctx);
        }
        let mut response = response.unwrap_or_else(|| {
            let (response, act) = self.controls.event(self.id, e, ctx);
            if let Some(act) = act {
                self.act(act, ctx);
            }
            response
        });
        if !own && !response.handled {
            if let Some(more) = self.on_map(e, ctx) {
                response = EventResponse {
                    release_focus: false,
                    ..response.merge(more)
                };
            } else if let Event::PointerMove(pos) = *e {
                if self.bounds.contains_half_open(pos) && response.cursor.is_none() {
                    response.cursor = Some(CursorIcon::Grab);
                }
            }
        }
        response.request_tick |= self.wants_tick();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if id == self.id && matches!(action, AccessAction::Focus) {
            self.controls.set_focus(None);
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        let Some(act) = self.controls.access(id, action) else {
            return EventResponse::IGNORED;
        };
        if let Some(act) = act {
            self.act(act, ctx);
        }
        EventResponse {
            request_focus: true,
            request_tick: self.wants_tick(),
            ..EventResponse::HANDLED_REPAINT
        }
    }
}
