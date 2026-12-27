//! A small app for a day: how somebody feels and sleeps, their training, their home and their
//! music. All of it is made from the cards for daily life, and what happens in one is seen in
//! the others.
use super::{
    glance::daily,
    stage::{Held, Screen, entered},
};
use rusty_gui::{AccessAction, Router, input::RouteItem, prelude::*};

/// What the places of the app are called.
const NAMES: [(&str, IconName); 5] = [
    ("Today", IconName::Sun),
    ("Body", IconName::Person),
    ("Training", IconName::Flag),
    ("Home", IconName::Home),
    ("Music", IconName::Waveform),
];
/// The minute of this day.
const NOW: u16 = 14 * 60 + 25;
/// The narrowest large card, and how high it is.
const LARGE: Size = Size {
    width: 300.,
    height: 372.,
};
/// The same for a small one.
const SMALL: Size = Size {
    width: 148.,
    height: 164.,
};
const TABS: usize = 0;
const PAGE: usize = 1;

type Make = fn() -> Box<dyn Widget>;
fn at(page: usize) -> Box<dyn Widget> {
    Box::new(Screen(GoodDay::new().at_page(page), 844.))
}
/// The app at each of its places.
#[allow(dead_code)]
pub const SAMPLES: [(&str, Make); 5] = [
    ("today", || at(0)),
    ("body", || at(1)),
    ("training", || at(2)),
    ("home", || at(3)),
    ("music", || at(4)),
];
/// The app as it has a page of its own in the gallery.
#[allow(dead_code)]
pub const APP: [(&str, Make); 1] = [SAMPLES[0]];

/// Cards beside each other, as many as have room.
struct Cards {
    id: WidgetId,
    router: Router<usize>,
    items: Vec<Box<dyn Widget>>,
    rects: Vec<Rect>,
    least: Size,
    lead: bool,
}
impl Cards {
    fn new(least: Size, items: Vec<Box<dyn Widget>>) -> Self {
        Self {
            id: WidgetId::next(),
            router: Router::new(),
            rects: vec![Rect::ZERO; items.len()],
            items,
            least,
            lead: false,
        }
    }
    /// The first card is large. The others stand beside it, or below it on a phone.
    fn with_lead(mut self) -> Self {
        self.lead = true;
        self
    }
    /// Where each card goes in `r`, and how high they are together.
    fn places(&self, r: Rect, ctx: &UiContext<'_>) -> (Vec<Rect>, f32) {
        let gap = ctx.theme.spacing.s4;
        let (mut all, mut room, mut least) = (Vec::new(), r, self.least);
        let mut high = 0.;
        if self.lead {
            let beside = r.width >= 700.;
            let wide = if beside {
                (r.width * 0.42).round()
            } else {
                r.width
            };
            all.push(Rect::new(r.x, r.y, wide, LARGE.height));
            high = LARGE.height;
            if beside {
                room = Rect::new(r.x + wide + gap, r.y, r.width - wide - gap, r.height);
                least.height = (LARGE.height - gap) * 0.5;
            } else {
                room.y += LARGE.height + gap;
            }
        }
        let rest = self.items.len() - all.len();
        let columns = ((room.width + gap) / (least.width + gap)) as usize;
        let columns = columns.clamp(1, if self.lead { 3 } else { rest.max(1) });
        let wide = (room.width - gap * (columns - 1) as f32) / columns as f32;
        for i in 0..rest {
            let (column, row) = ((i % columns) as f32, (i / columns) as f32);
            let (x, y) = (
                room.x + (wide + gap) * column,
                room.y + (least.height + gap) * row,
            );
            all.push(Rect::new(x, y, wide, least.height));
            high = f32::max(high, y + least.height - r.y);
        }
        (all, high)
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let focus = self.router.focused().and_then(|i| self.items.get(*i));
        self.router.paint_ctx(self.id, focus.map(|w| w.id()), ctx)
    }
}
impl Widget for Cards {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let high = self.places(Rect::new(0., 0., c.max_width, 0.), ctx).1;
        c.constrain(Size::new(c.max_width, high))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.rects = self.places(r, ctx).0;
        let child = self.child(ctx);
        let nodes = self.items.iter_mut().zip(&self.rects);
        let nodes = nodes.map(|(w, r)| w.layout(*r, &child)).collect();
        LayoutNode::new(self.id, "Cards", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let child = self.child(ctx);
        for w in &self.items {
            w.paint(c, &child);
        }
    }
    fn wants_tick(&self) -> bool {
        self.items.iter().any(|w| w.wants_tick())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let awake = self.items.iter().filter(|w| w.wants_tick());
        awake
            .map(|w| w.tick_interval_ms())
            .reduce(|a, b| Some(a?.min(b?)))
            .flatten()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let rects = &self.rects;
        let items = self.items.iter_mut().enumerate();
        let mut items: Vec<_> = items
            .map(|(i, w)| RouteItem::leaf(i, rects[i], w.as_mut()))
            .collect();
        entered(&mut self.router, self.id, &mut items, e, ctx);
        self.router.route(self.id, &mut items, e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.child(ctx);
        for (i, w) in self.items.iter_mut().enumerate() {
            let r = w.handle_accessibility_action(target, action, &child);
            if r.handled || r.request_focus {
                if r.request_focus {
                    self.router.set_focused(Some(i));
                }
                return r;
            }
        }
        EventResponse::IGNORED
    }
}

/// A small card that opens a place of the app.
struct Door {
    button: Button,
    card: Box<dyn Widget>,
    rect: Rect,
}
impl Door {
    fn new(name: &str, card: Box<dyn Widget>) -> Held<Self> {
        Held::new(Self {
            button: Button::new(name).with_variant(ButtonVariant::Ghost),
            card,
            rect: Rect::ZERO,
        })
    }
}
impl Widget for Door {
    fn id(&self) -> WidgetId {
        self.button.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.card.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.rect = r;
        // The words of the card are those of the button.
        let words = self.card.layout(r, ctx).label;
        self.button.set_label(&words);
        self.button.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.card.paint(c, ctx);
        if ctx.is_focus_visible(self.id()) {
            let t = ctx.theme;
            let round = CornerRadii::all(t.radii.xxl);
            let color = t.palette.focus;
            c.draw_focus_ring(self.rect, round, t.focus_width, t.focus_offset, color);
        }
    }
    fn wants_tick(&self) -> bool {
        self.card.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.card.tick_interval_ms()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if matches!(e, Event::Tick { .. }) {
            return self.card.handle_event(e, ctx);
        }
        self.button.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.button.handle_accessibility_action(id, action, ctx)
    }
}

/// The cards that a person works with.
struct Big {
    night: Held<BedtimeDial>,
    pressure: Held<PressureLog>,
    cycle: Held<CycleRing>,
    mood: Held<MoodDay>,
    care: Held<CareDay>,
    level: Held<SpiritLevel>,
    pour: Held<PourOver>,
    barbell: Held<BarbellLoad>,
    muscles: Held<MuscleMap>,
    run: Held<RunSplits>,
    beat: Held<Metronome>,
    tuner: Held<PitchTuner>,
}
/// Their small copies on the first page.
struct Small {
    night: Held<BedtimeDial>,
    pressure: Held<PressureLog>,
    care: Held<CareDay>,
    muscles: Held<MuscleMap>,
    run: Held<RunSplits>,
    pour: Held<PourOver>,
}

type Page = Scrollable<Container<Column>>;
fn fill() -> Sizing {
    Sizing::new(Length::Fill, Length::Shrink)
}
fn page(title: &str, cards: Cards) -> Page {
    let column = Column::new()
        .with_gap(16.)
        .push_sized(SectionTitle::new(title), fill())
        .push_sized(cards, fill());
    let page = Container::new(column).with_padding(Insets::symmetric(16., 16.));
    Scrollable::new(page.with_max_width(1080.))
}

/// The places beside each other, for a wide window.
fn choice() -> SegmentedControl {
    let options = NAMES.iter().map(|(n, _)| SegmentOption::new(*n, *n));
    SegmentedControl::new(options.collect()).with_label("Places")
}

pub struct GoodDay {
    id: WidgetId,
    router: Router<usize>,
    tabs: TabBar,
    choice: SegmentedControl,
    pages: Vec<Page>,
    /// The small cards, and the place that each one opens.
    doors: Vec<(Held<Door>, usize)>,
    big: Big,
    small: Small,
    page: usize,
    wide: bool,
    tabs_at: Rect,
    page_at: Rect,
    /// Seconds since the shelf was touched, and since the string was struck.
    shelf: Option<f32>,
    string: Option<f32>,
    /// The string that was struck last.
    struck: Option<usize>,
}
impl GoodDay {
    pub fn new() -> Self {
        let night = || daily::bedtime().with_now(NOW);
        let big = Big {
            night: Held::new(night()),
            pressure: Held::new(daily::pressure()),
            cycle: Held::new(daily::cycle()),
            mood: Held::new(daily::mood()),
            care: Held::new(daily::care()),
            level: Held::new(daily::level()),
            pour: Held::new(PourOver::new("Morning cup", 165., daily::pours())),
            barbell: Held::new(daily::barbell()),
            muscles: Held::new(daily::muscles()),
            run: Held::new(daily::run()),
            beat: Held::new(daily::metronome()),
            tuner: Held::new(PitchTuner::new("Guitar").with_strings(TunerString::guitar())),
        };
        let size = GlanceSize::Small;
        let small = Small {
            night: Held::new(night().with_size(size)),
            pressure: Held::new(daily::pressure().with_size(size)),
            care: Held::new(daily::care().with_size(size)),
            muscles: Held::new(daily::muscles().with_size(size)),
            run: Held::new(daily::run().with_size(size)),
            pour: Held::new(PourOver::new("Morning cup", 165., daily::pours()).with_size(size)),
        };
        let doors = vec![
            (Door::new("Muscles", Box::new(small.muscles.share())), 2),
            (Door::new("Run", Box::new(small.run.share())), 2),
            (Door::new("Night", Box::new(small.night.share())), 1),
            (Door::new("Pressure", Box::new(small.pressure.share())), 1),
            (Door::new("Care", Box::new(small.care.share())), 3),
            (Door::new("Coffee", Box::new(small.pour.share())), 3),
        ];
        let mut first: Vec<Box<dyn Widget>> = vec![Box::new(big.mood.share())];
        for (door, _) in &doors {
            first.push(Box::new(door.share()));
        }
        macro_rules! large {
            ($($card:ident),*) => {
                Cards::new(LARGE, vec![$(Box::new(big.$card.share())),*])
            };
        }
        let pages = vec![
            page("Good afternoon", Cards::new(SMALL, first).with_lead()),
            page("Sleep and health", large![night, pressure, cycle]),
            page("Leg day", large![barbell, muscles, run]),
            page("Around the house", large![care, pour, level]),
            page("Practice", large![beat, tuner]),
        ];
        Self {
            id: WidgetId::next(),
            router: Router::new(),
            tabs: TabBar::new(NAMES.map(|(name, icon)| TabBarItem::new(name, icon))),
            choice: choice(),
            pages,
            doors,
            big,
            small,
            page: 0,
            wide: false,
            tabs_at: Rect::ZERO,
            page_at: Rect::ZERO,
            shelf: None,
            string: None,
            struck: None,
        }
    }
    /// Opens one of its places without a press.
    pub fn at_page(mut self, page: usize) -> Self {
        self.open(page.min(NAMES.len() - 1));
        self
    }
    fn open(&mut self, page: usize) {
        if page == 3 && self.page != 3 {
            // Somebody lifts the shelf until it is level.
            self.shelf = Some(0.);
        }
        self.page = page;
        self.tabs.set_selected(page);
        if self.choice.selected() != Some(NAMES[page].0) {
            self.choice = choice().with_selected(NAMES[page].0);
        }
    }
    /// What happens in one card reaches the others.
    fn tell(&mut self) -> bool {
        let (big, small) = (&self.big, &self.small);
        let mut changed = false;
        if let Some([bed, up]) = big.night.with(BedtimeDial::take_change) {
            small.night.with(|n| n.set_night(bed, up));
            changed = true;
        }
        for event in big.barbell.with(BarbellLoad::take_events) {
            if let BarbellEvent::Set(_, done) = event {
                // Every set of squats is felt in the legs.
                let sign = if done { 1. } else { -1. };
                for card in [&big.muscles, &small.muscles] {
                    card.with(|m| {
                        for (muscle, load) in [
                            (Muscle::Quads, 0.25),
                            (Muscle::Glutes, 0.2),
                            (Muscle::Hamstrings, 0.1),
                            (Muscle::LowerBack, 0.08),
                        ] {
                            m.add_load(muscle, sign * load);
                        }
                    });
                }
            }
            changed = true;
        }
        if !big.care.with(CareDay::take_events).is_empty() {
            let entries = big.care.with(|c| c.entries().to_vec());
            small.care.with(|c| c.set_entries(entries));
            changed = true;
        }
        if big.pressure.with(PressureLog::take_add) {
            let readings = big.pressure.with(|p| {
                let mut all = p.readings().to_vec();
                all.push(PressureReading::new(116., 75., "Now").with_pulse(60.));
                all
            });
            for card in [&big.pressure, &small.pressure] {
                card.with(|p| p.set_readings(readings.clone()));
            }
            changed = true;
        }
        for event in big.pour.with(PourOver::take_events) {
            if let PourEvent::Running(on) = event {
                small.pour.with(|p| p.set_running(on));
            }
            changed = true;
        }
        // These have nobody to tell in this app.
        big.beat.with(Metronome::take_beats);
        big.mood.with(MoodDay::take_entry);
        big.cycle.with(CycleRing::take_changes);
        changed
    }
    /// Plays the sensors: a hand on the shelf, and a string that is tightened.
    fn sense(&mut self, seconds: f32) -> bool {
        let mut changed = false;
        if let Some(at) = &mut self.shelf {
            *at += seconds;
            let left = (1. - *at / 6.).max(0.);
            let shake = (*at * 5.).sin() * 0.5 * left;
            let tilt = [4.2 * left * left + shake, -2.6 * left * left + shake * 0.6];
            self.big.level.with(|l| l.set_tilt(tilt));
            if left == 0. {
                self.shelf = None;
            }
            changed = true;
        }
        let held = self.big.tuner.with(|t| t.string());
        if let (Some(at), Some(held)) = (&mut self.string, held) {
            *at += seconds;
            let left = (1. - *at / 5.).max(0.);
            let cents = -34. * left * left;
            let right = TunerString::guitar()[held].hertz;
            let sounds = (*at < 8.).then(|| right * 2_f32.powf(cents / 1200.));
            self.big.tuner.with(|t| t.set_pitch(sounds));
            if sounds.is_none() {
                self.string = None;
            }
            changed = true;
        }
        changed
    }
    fn run(&mut self, e: &Event) -> EventResponse {
        let mut changed = self.tell();
        if let Event::Tick { dt_ms } = e {
            changed |= self.sense(dt_ms.min(100.) / 1000.);
        }
        let held = self.big.tuner.with(|t| t.string());
        if held != self.struck {
            // A string that was chosen is struck.
            self.string = held.map(|_| 0.);
            self.struck = held;
            changed = true;
        }
        if let Some(page) = self.tabs.take_choice() {
            self.open(page);
            changed = true;
        }
        if self.choice.take_changed() {
            let name = self.choice.selected().unwrap_or("Today");
            let page = NAMES.iter().position(|n| n.0 == name).unwrap_or(0);
            self.open(page);
            changed = true;
        }
        let opened = self.doors.iter();
        let mut opened = opened.filter(|d| d.0.with(|door| door.button.was_clicked()));
        if let Some(page) = opened.next().map(|d| d.1) {
            self.open(page);
            changed = true;
        }
        EventResponse {
            needs_repaint: changed,
            request_tick: self.wants_tick(),
            ..EventResponse::IGNORED
        }
    }
    fn focus(&self) -> Option<WidgetId> {
        match *self.router.focused()? {
            TABS if self.wide => Some(self.choice.id()),
            TABS => Some(self.tabs.id()),
            page => self.pages.get(page - PAGE).map(|p| p.id()),
        }
    }
    /// The bar with the places and the open page, in the order the keyboard goes.
    fn items(&mut self) -> Vec<RouteItem<'_, usize>> {
        let page = &mut self.pages[self.page];
        let page = RouteItem::leaf(PAGE + self.page, self.page_at, page);
        if self.wide {
            vec![RouteItem::leaf(TABS, self.tabs_at, &mut self.choice), page]
        } else {
            vec![page, RouteItem::leaf(TABS, self.tabs_at, &mut self.tabs)]
        }
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let s = ctx.theme.spacing;
        self.wide = r.width >= 700.;
        let room = Constraints::loose(Size::new(r.width, r.height));
        if self.wide {
            let size = self.choice.measure(room, ctx);
            let wide = size.width.max(480.).min(r.width - s.s8);
            let x = r.x + ((r.width - wide) * 0.5).round();
            self.tabs_at = Rect::new(x, r.y + s.s4, wide, size.height);
            let y = self.tabs_at.bottom() + s.s2;
            self.page_at = Rect::new(r.x, y, r.width, (r.bottom() - y).max(1.));
        } else {
            let high = self.tabs.measure(room, ctx).height;
            self.tabs_at = Rect::new(r.x, r.bottom() - high, r.width, high);
            self.page_at = Rect::new(r.x, r.y, r.width, (r.height - high).max(1.));
        }
    }
}
impl Widget for GoodDay {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.arrange(r, ctx);
        let all = self.router.paint_ctx(self.id, self.focus(), ctx);
        let nodes = self.items().into_iter();
        let nodes = nodes.map(|i| i.widget.layout(i.rect, &all)).collect();
        LayoutNode::new(self.id, "Good day", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let all = self.router.paint_ctx(self.id, self.focus(), ctx);
        self.pages[self.page].paint(c, &all);
        if self.wide {
            self.choice.paint(c, &all);
        } else {
            self.tabs.paint(c, &all);
        }
    }
    fn wants_tick(&self) -> bool {
        let sensor =
            (self.page == 3 && self.shelf.is_some()) || (self.page == 4 && self.string.is_some());
        sensor
            || self.tabs.wants_tick()
            || self.choice.wants_tick()
            || self.pages[self.page].wants_tick()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut router = std::mem::replace(&mut self.router, Router::new());
        let id = self.id;
        let mut items = self.items();
        entered(&mut router, id, &mut items, e, ctx);
        let response = router.route(id, &mut items, e, ctx);
        self.router = router;
        response.merge(self.run(e))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.router.paint_ctx(self.id, self.focus(), ctx);
        let (mut found, mut response) = (None, EventResponse::IGNORED);
        for item in self.items() {
            let key = item.key;
            let r = item
                .widget
                .handle_accessibility_action(target, action, &child);
            if r.handled || r.request_focus {
                (found, response) = (Some(key), r);
                break;
            }
        }
        if response.request_focus {
            self.router.set_focused(found);
        }
        response.merge(self.run(&Event::PointerMove(Point::new(-1., -1.))))
    }
}
